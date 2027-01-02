//! The placement map, one line of text that the witnesses give to a node, and that a node keeps in a file.

use crate::common::Rng;
use crate::{each, judge, scar};
use snc_core::SLOTS;
use snc_core::cluster::Arrival;
use snc_core::placement::{Move, Node, Placement, Seat, Space, hex};

const STATES: [&str; 4] = ["prepared", "sealed", "staged", "committed"];

/// A map as its words, each number still a text.
#[derive(Clone)]
pub struct Words {
    version: String,
    cluster: String,
    epoch: String,
    nodes: Vec<[String; 3]>,
    groups: Vec<(String, String, Vec<[String; 3]>)>,
    slots: Vec<[String; 2]>,
    under_way: Option<[String; 6]>,
    arrived: Vec<[String; 3]>,
}

fn number(v: &str, least: u64, most: u64) -> Option<u64> {
    let digits = (1..=20).contains(&v.len()) && v.bytes().all(|c| c.is_ascii_digit());
    let n: u128 = digits.then(|| v.parse().unwrap())?;
    u64::try_from(n).ok().filter(|n| (least..=most).contains(n))
}

fn sixteen(v: &str) -> Option<[u8; 16]> {
    let digits = v.len() == 32 && v.bytes().all(|c| c.is_ascii_hexdigit());
    digits.then(|| std::array::from_fn(|i| u8::from_str_radix(&v[2 * i..2 * i + 2], 16).unwrap()))
}

impl Words {
    pub fn base(rng: &mut Rng) -> Words {
        let text = |n: u64| n.to_string();
        let groups = 1 + rng.below(4);
        let epoch = 2 + rng.below(1 << 40);
        let mut left = SLOTS as u64;
        let mut slots: Vec<[String; 2]> = Vec::new();
        while left > 0 {
            let n = 1 + rng.below(left.min(1500));
            slots.push([text(rng.below(groups)), text(n)]);
            left -= n;
        }
        let uuid = |rng: &mut Rng| hex(&[rng.next().to_le_bytes(), rng.next().to_le_bytes()].concat());
        let mut at = 0;
        let mut arrived = Vec::new();
        for _ in 0..rng.below(4) {
            at += 1 + rng.below(1000);
            arrived.push([text(at), format!("{:x}", 1 + rng.next() / 2), text(1 + rng.below(epoch))]);
        }
        let v2 = rng.chance(70);
        let moving = groups > 1 && rng.chance(50);
        Words {
            version: if v2 { "v2" } else { "v1" }.into(),
            cluster: uuid(rng),
            epoch: text(epoch),
            nodes: (0..3 * groups).map(|n| [text(n + 1), format!("host-{n}"), text(rng.below(65536))]).collect(),
            groups: (0..groups)
                .map(|g| {
                    let seat = |k| [text(3 * g + k + 1), text(7000 + k), text(6000 + k)];
                    (text(1 + rng.below(256)), uuid(rng), (0..3).map(seat).collect())
                })
                .collect(),
            slots,
            under_way: moving.then(|| {
                let state = STATES[rng.below(4) as usize].into();
                [
                    format!("{:016x}", 1 + rng.next() / 2),
                    text(rng.below(4096)),
                    text(0),
                    text(1),
                    text(epoch + 1),
                    state,
                ]
            }),
            arrived: if v2 { arrived } else { Vec::new() },
        }
    }

    pub fn line(&self) -> Vec<String> {
        let list = |k: &str, v: Vec<String>| format!("{k}={}", v.join(","));
        let groups = self.groups.iter().map(|(n, id, seats)| {
            format!("{n}/{id}/{}", seats.iter().map(|s| s.join(":")).collect::<Vec<_>>().join("+"))
        });
        let mut all = vec![
            self.version.clone(),
            format!("cluster={}", self.cluster),
            format!("epoch={}", self.epoch),
            list("nodes", self.nodes.iter().map(|[id, host, port]| format!("{id}@{host}:{port}")).collect()),
            list("groups", groups.collect()),
            list("slots", self.slots.iter().map(|r| r.join("*")).collect()),
        ];
        all.extend(self.under_way.iter().map(|m| format!("move={}", m.join(":"))));
        if !self.arrived.is_empty() {
            all.push(list("arrived", self.arrived.iter().map(|a| a.join(":")).collect()));
        }
        all
    }

    /// The map that these words are, if they are one.
    pub fn map(&self) -> Option<Placement> {
        let v2 = match &*self.version {
            "v1" => self.arrived.is_empty().then_some(false)?,
            "v2" => true,
            _ => return None,
        };
        let (port, most) = (65535, u64::MAX);
        let epoch = number(&self.epoch, 1, most)?;
        let mut nodes: Vec<Node> = Vec::new();
        for [id, host, admin] in &self.nodes {
            let id = number(id, 0, u32::MAX.into())? as u32;
            if host.is_empty() || nodes.iter().any(|n| n.id == id) {
                return None;
            }
            nodes.push(Node { id, host: host.clone(), admin_port: number(admin, 0, port)? as u16 });
        }
        let (mut groups, mut seated) = (Vec::new(), Vec::new());
        for (shards, uuid, members) in &self.groups {
            let mut seats = Vec::new();
            for [node, link, client] in members {
                let node = number(node, 0, u32::MAX.into())? as u32;
                if seated.contains(&node) || nodes.iter().all(|n| n.id != node) {
                    return None;
                }
                seated.push(node);
                let (link_port, client_port) = (number(link, 1, port)? as u16, number(client, 0, port)? as u16);
                seats.push(Seat { node, link_port, client_port });
            }
            if seats.is_empty() {
                return None;
            }
            groups.push(Space { shards: number(shards, 1, 256)? as u16, uuid: sixteen(uuid)?, seats });
        }
        let last = (groups.len() as u64).checked_sub(1)?;
        let mut slots = Vec::new();
        for [group, n] in &self.slots {
            let g = number(group, 0, last)? as u8;
            slots.extend(vec![g; number(n, 1, SLOTS as u64)? as usize]);
        }
        let under_way = match &self.under_way {
            None => None,
            Some([id, slot, from, to, epoch, state]) => {
                let hexed = id.len() == 16 && id.bytes().all(|c| c.is_ascii_hexdigit());
                let id = hexed.then(|| u64::from_str_radix(id, 16).unwrap()).filter(|&n| n != 0)?;
                let (slot, from, to) = (number(slot, 0, 4095)? as u16, number(from, 0, last)?, number(to, 0, last)?);
                let (from, to) = (from != to).then_some((from as u16, to as u16))?;
                let state = STATES.into_iter().find(|s| s == state)?;
                Some(Move { id, slot, from, to, epoch: number(epoch, 0, most)?, state })
            }
        };
        let (mut arrived, mut next) = ([Arrival::default(); SLOTS], 0);
        for words @ [slot, by, from] in &self.arrived {
            let low =
                (1..=16).contains(&by.len()) && by.bytes().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase());
            if !low || words.iter().any(|w| w.len() > 1 && w.starts_with('0')) {
                return None;
            }
            let by = u64::from_str_radix(by, 16).ok().filter(|&n| n != 0)?;
            let slot = number(slot, next, 4095)?;
            arrived[slot as usize] = Arrival { by, epoch: number(from, 1, epoch)? };
            next = slot + 1;
        }
        let (cluster, slots) = (sixteen(&self.cluster)?, slots.try_into().ok()?);
        Some(Placement { v2, cluster, epoch, nodes, groups, slots, under_way, arrived })
    }

    /// Any of its numbers and names.
    fn any(&mut self, rng: &mut Rng) -> &mut String {
        let pick = |n: usize, rng: &mut Rng| rng.below(n as u64) as usize;
        match rng.below(9) {
            0 => &mut self.epoch,
            1 => &mut self.cluster,
            2 => {
                let n = pick(self.nodes.len(), rng);
                &mut self.nodes[n][pick(3, rng)]
            }
            3 => {
                let g = pick(self.groups.len(), rng);
                if rng.chance(50) { &mut self.groups[g].0 } else { &mut self.groups[g].1 }
            }
            4 => {
                let (g, s) = (pick(self.groups.len(), rng), pick(3, rng));
                &mut self.groups[g].2[s][pick(3, rng)]
            }
            5 => {
                let r = pick(self.slots.len(), rng);
                &mut self.slots[r][pick(2, rng)]
            }
            6 if self.under_way.is_some() => &mut self.under_way.as_mut().unwrap()[pick(6, rng)],
            7 if !self.arrived.is_empty() => {
                let a = pick(self.arrived.len(), rng);
                &mut self.arrived[a][pick(3, rng)]
            }
            8 => &mut self.version,
            _ => &mut self.epoch,
        }
    }
}

/// Another text in place of `v`. None has a character that divides a map's words.
pub fn other(v: &str, rng: &mut Rng) -> String {
    let n: u64 = v.parse().unwrap_or(7);
    match rng.below(20) {
        0 => String::new(),
        1 => "0".into(),
        2 => format!("0{v}"),
        3 => format!("-{v}"),
        4 => format!("{v}x"),
        5 => "18446744073709551615".into(),
        6 => "18446744073709551616".into(),
        7 => "000000000000000000001".into(),
        8 => "340282366920938463463374607431768211457".into(),
        9 => n.wrapping_add(1).to_string(),
        10 => n.wrapping_sub(1).to_string(),
        11 => [255u64, 256, 257, 4095, 4096, 65535, 65536, 1 << 32][rng.below(8) as usize].to_string(),
        12 => v.to_uppercase(),
        13 => v.chars().rev().collect(),
        14 => v.chars().take(v.len() / 2).collect(),
        15 => "\u{0661}".into(), // a digit, but not one of ours
        16 => "v1".into(),
        17 => STATES[rng.below(4) as usize].into(),
        18 => rng.below(5).to_string(),
        _ => rng.next().to_string(),
    }
}

#[test]
fn placement() {
    each(
        |_| (),
        |(), _, rng| {
            let mut w = Words::base(rng);
            let want = w.map();
            judge(&"untouched", &want, Placement::decode(&w.line().join(" ")).ok_or(()));
            match rng.below(8) {
                0..5 => {
                    for _ in 0..1 + rng.below(4) / 3 {
                        let at = w.any(rng);
                        *at = other(at, rng);
                    }
                    let text = w.line().join(" ");
                    judge(&text, &w.map(), Placement::decode(&text).ok_or(()));
                }
                // A word gone, one nobody knows, or in another order.
                5 => {
                    let mut words = w.line();
                    let at = 1 + rng.below(words.len() as u64 - 1) as usize;
                    let gone = words.remove(at);
                    let want = match rng.below(4) {
                        0 if gone.starts_with("move") => {
                            w.under_way = None;
                            w.map()
                        }
                        0 if gone.starts_with("arrived") => {
                            w.arrived.clear();
                            w.map()
                        }
                        0 => None,
                        1 => {
                            words.insert(at, gone.to_uppercase());
                            None
                        }
                        2 => {
                            words.insert(at, gone.replace('=', ""));
                            None
                        }
                        _ => {
                            words.push(gone);
                            want
                        }
                    };
                    let text = words.join("  ");
                    judge(&text, &want, Placement::decode(&text).ok_or(()));
                }
                // Any bytes: if it is a map at all, it is one that can be written.
                _ => {
                    let mut b = w.line().join(" ").into_bytes();
                    if rng.chance(50) {
                        b.truncate(rng.below(b.len() as u64) as usize + 1);
                    }
                    let end = b.len();
                    scar(&mut b, (0, end), rng);
                    let text = String::from_utf8_lossy(&b);
                    if let Some(p) = Placement::decode(&text) {
                        assert_eq!(Placement::decode(&p.to_string()).as_ref(), Some(&p), "{text}");
                        (0..SLOTS).for_each(|s| assert!(usize::from(p.slots[s]) < p.groups.len(), "{text}"));
                        p.map();
                    }
                }
            }
        },
    );
}
