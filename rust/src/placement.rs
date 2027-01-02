//! The placement map as the witnesses hold it and a node keeps it on disk (include/snc/placement.h): one line of text,
//! v1 or v2. v2 also says which move gave a slot to its group.

use std::collections::BTreeSet;
use std::fmt::{self, Write as _};

use crate::cluster::{Arrival, Group, MAX_GROUPS, Map, Member};
use crate::id::SLOTS;
use crate::wal::MAX_SHARDS;

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Node {
    pub id: u32,
    pub host: String,
    /// 0: not given.
    pub admin_port: u16,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Seat {
    pub node: u32,
    pub link_port: u16,
    pub client_port: u16,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Space {
    pub shards: u16,
    pub uuid: [u8; 16],
    pub seats: Vec<Seat>,
}

/// A slot's move that is under way, or was last.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Move {
    pub id: u64,
    pub slot: u16,
    pub from: u16,
    pub to: u16,
    /// What its commit makes the map's.
    pub epoch: u64,
    /// One of `STATES`.
    pub state: &'static str,
}

const STATES: [&str; 4] = ["prepared", "sealed", "staged", "committed"];

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Placement {
    pub v2: bool,
    pub cluster: [u8; 16],
    pub epoch: u64,
    pub nodes: Vec<Node>,
    pub groups: Vec<Space>,
    pub slots: [u8; SLOTS],
    pub under_way: Option<Move>,
    pub arrived: [Arrival; SLOTS],
}

impl Placement {
    /// A cluster's first: consecutive slots to each group, as many as its part of all shards.
    pub fn initial(cluster: [u8; 16], nodes: Vec<Node>, groups: Vec<Space>) -> Result<Placement, String> {
        for g in &groups {
            let lacks = if g.shards == 0 { "shards" } else { "members" };
            if g.shards == 0 || g.seats.is_empty() {
                return Err(format!("cluster: a group with no {lacks}"));
            }
        }
        let bare = |g: &Space| Group { shards: g.shards, members: Vec::new() };
        let slots = Map::new(groups.iter().map(bare).collect())?.group_of;
        let arrived = [Arrival::default(); SLOTS];
        let p = Placement { v2: false, cluster, epoch: 1, nodes, groups, slots, under_way: None, arrived };
        let whole = Placement::decode(&p.to_string()).is_some();
        whole.then_some(p).ok_or("placement: unknown or repeated node".into())
    }

    /// None: malformed. Nothing of such a map is used.
    pub fn decode(text: &str) -> Option<Placement> {
        let mut words = text.split_ascii_whitespace();
        let v2 = match words.next()? {
            "v1" => false,
            "v2" => true,
            _ => return None,
        };
        let (mut cluster, mut epoch, mut nodes, mut groups, mut slots) = (None, None, None, None, None);
        let (mut under_way, mut arrived) = (None, None);
        for w in words {
            let (k, v) = w.split_once('=')?;
            match k {
                "cluster" => cluster = Some(uuid(v)?),
                "epoch" => epoch = Some(number(v, u64::MAX).filter(|&e| e != 0)?),
                "nodes" => nodes.get_or_insert_with(Vec::new).extend(each(v, ',', node)?),
                "groups" => groups.get_or_insert_with(Vec::new).extend(each(v, ',', space)?),
                "slots" => slots = Some(slot_runs(v)?),
                "move" => under_way = Some(one_move(v)?),
                "arrived" if v2 && arrived.is_none() => arrived = Some(arrivals(v)?),
                _ => return None,
            }
        }
        let arrived = arrived.unwrap_or([Arrival::default(); SLOTS]);
        let (cluster, epoch, nodes, groups, slots) = (cluster?, epoch?, nodes?, groups?, slots?);
        let p = Placement { v2, cluster, epoch, nodes, groups, slots, under_way, arrived };
        p.coherent().then_some(p)
    }

    /// Whether everything it names is there.
    fn coherent(&self) -> bool {
        let n = self.groups.len();
        let (mut ids, mut used) = (BTreeSet::new(), BTreeSet::new());
        (1..=MAX_GROUPS).contains(&n)
            && self.nodes.iter().all(|x| ids.insert(x.id))
            && self.groups.iter().flat_map(|g| &g.seats).all(|s| ids.contains(&s.node) && used.insert(s.node))
            && self.slots.iter().all(|&g| usize::from(g) < n)
            && self.arrived.iter().all(|a| a.epoch <= self.epoch)
            && self.under_way.iter().all(|m| usize::from(m.from) < n && usize::from(m.to) < n)
    }

    /// The move that takes a slot from `group`, unless the slot is gone already.
    pub fn leaving(&self, group: u16) -> Option<Move> {
        self.under_way.clone().filter(|m| m.from == group && m.state != "committed")
    }

    /// The group and the member that this node is.
    pub fn find(&self, id: u32) -> Option<(u16, u16)> {
        let member = |g: &Space| (0..).zip(&g.seats).find(|(_, s)| s.node == id).map(|(m, _)| m);
        (0..).zip(&self.groups).find_map(|(i, g)| Some((i, member(g)?)))
    }

    pub fn node(&self, id: u32) -> &Node {
        self.nodes.iter().find(|n| n.id == id).expect("checked by decode")
    }

    pub fn map(&self) -> Map {
        let member = |s: &Seat| Member {
            name: format!("node-{}", s.node),
            host: self.node(s.node).host.clone(),
            link_port: s.link_port,
            client_port: s.client_port,
        };
        let group = |g: &Space| Group { shards: g.shards, members: g.seats.iter().map(member).collect() };
        let groups = self.groups.iter().map(group).collect();
        Map { groups, group_of: self.slots, arrived: self.arrived, epoch: self.epoch }
    }
}

impl fmt::Display for Placement {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let list = |f: &mut fmt::Formatter<'_>, key: &str, all: Vec<String>| write!(f, " {key}={}", all.join(","));
        write!(f, "{} cluster={} epoch={}", if self.v2 { "v2" } else { "v1" }, hex(&self.cluster), self.epoch)?;
        list(f, "nodes", self.nodes.iter().map(|n| format!("{}@{}:{}", n.id, n.host, n.admin_port)).collect())?;
        let seat = |s: &Seat| format!("{}:{}:{}", s.node, s.link_port, s.client_port);
        let group = |g: &Space| {
            let seats: Vec<_> = g.seats.iter().map(seat).collect();
            format!("{}/{}/{}", g.shards, hex(&g.uuid), seats.join("+"))
        };
        list(f, "groups", self.groups.iter().map(group).collect())?;
        let runs = self.slots.chunk_by(|a, b| a == b);
        list(f, "slots", runs.map(|r| format!("{}*{}", r[0], r.len())).collect())?;
        if let Some(m) = &self.under_way {
            write!(f, " move={:016x}:{}:{}:{}:{}:{}", m.id, m.slot, m.from, m.to, m.epoch, m.state)?;
        }
        let came = self.arrived.iter().enumerate().filter(|(_, a)| a.by != 0);
        let came: Vec<_> = came.map(|(s, a)| format!("{s}:{:x}:{}", a.by, a.epoch)).collect();
        if came.is_empty() { Ok(()) } else { list(f, "arrived", came) }
    }
}

pub fn hex(b: &[u8]) -> String {
    b.iter().fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

fn each<'a, T>(v: &'a str, sep: char, one: impl Fn(&'a str) -> Option<T>) -> Option<Vec<T>> {
    if v.is_empty() { Some(Vec::new()) } else { v.split(sep).map(one).collect() }
}

fn number(v: &str, max: u64) -> Option<u64> {
    let digits = v.len() <= 20 && v.bytes().all(|c| c.is_ascii_digit());
    v.parse().ok().filter(|&n| digits && n <= max)
}

fn short(v: &str, max: usize) -> Option<u16> {
    number(v, max as u64).map(|n| n as u16)
}

fn port(v: &str) -> Option<u16> {
    short(v, 65535)
}

fn hex_digits(v: &str) -> bool {
    v.bytes().all(|c| c.is_ascii_hexdigit())
}

fn uuid(v: &str) -> Option<[u8; 16]> {
    (v.len() == 32 && hex_digits(v)).then(|| u128::from_str_radix(v, 16).ok().map(u128::to_be_bytes))?
}

fn node(v: &str) -> Option<Node> {
    let (id, at) = v.split_once('@')?;
    let (host, admin) = at.rsplit_once(':').filter(|(h, _)| !h.is_empty())?;
    Some(Node { id: number(id, u32::MAX.into())? as u32, host: host.into(), admin_port: port(admin)? })
}

fn space(v: &str) -> Option<Space> {
    let [shards, id, seats] = v.split('/').collect::<Vec<_>>()[..] else { return None };
    let shards = short(shards, MAX_SHARDS.into()).filter(|&n| n != 0)?;
    Some(Space { shards, uuid: uuid(id)?, seats: each(seats, '+', seat).filter(|s| !s.is_empty())? })
}

fn seat(v: &str) -> Option<Seat> {
    let [node, link, client] = v.split(':').collect::<Vec<_>>()[..] else { return None };
    let (node, link_port) = (number(node, u32::MAX.into())? as u32, port(link).filter(|&p| p != 0)?);
    Some(Seat { node, link_port, client_port: port(client)? })
}

fn slot_runs(v: &str) -> Option<[u8; SLOTS]> {
    let (mut slots, mut at) = ([0; SLOTS], 0);
    for run in each(v, ',', |r| r.split_once('*'))? {
        let n = usize::from(short(run.1, SLOTS).filter(|&n| n != 0)?);
        slots.get_mut(at..at + n)?.fill(short(run.0, MAX_GROUPS - 1)? as u8);
        at += n;
    }
    (at == SLOTS).then_some(slots)
}

fn one_move(v: &str) -> Option<Move> {
    let [id, slot, from, to, epoch, state] = v.split(':').collect::<Vec<_>>()[..] else { return None };
    let id = u64::from_str_radix(id, 16).ok().filter(|&n| n != 0 && id.len() == 16 && hex_digits(id))?;
    let (from, to) = (short(from, MAX_GROUPS - 1)?, short(to, MAX_GROUPS - 1)?);
    let (slot, epoch) = (short(slot, SLOTS - 1)?, number(epoch, u64::MAX)?);
    let state = STATES.into_iter().find(|s| *s == state)?;
    (from != to).then_some(Move { id, slot, from, to, epoch, state })
}

/// Only as they are written: in the order of the slots, and no number with a 0 before it.
fn arrivals(v: &str) -> Option<[Arrival; SLOTS]> {
    let (mut all, mut next) = ([Arrival::default(); SLOTS], 0);
    for a in each(v, ',', Some)? {
        let [slot, by, epoch] = a.split(':').collect::<Vec<_>>()[..] else { return None };
        let plain = [slot, by, epoch].iter().all(|n| n.len() == 1 || !n.starts_with('0'));
        let low = by.len() <= 16 && by.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'));
        let slot = usize::from(short(slot, SLOTS - 1).filter(|&s| s >= next && plain && low)?);
        let by = u64::from_str_radix(by, 16).ok().filter(|&n| n != 0)?;
        all[slot] = Arrival { by, epoch: number(epoch, u64::MAX).filter(|&e| e != 0)? };
        next = slot as u16 + 1;
    }
    Some(all)
}
