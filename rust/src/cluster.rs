//! Which replication group owns each slot (include/snc/cluster.h, docs/CLUSTER.md).

use std::array::from_fn;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering::Relaxed};

use crate::id::SLOTS;
use crate::placement::Placement;
use crate::slot;
use crate::wal::MAX_SHARDS;
use crate::xxh3::xxh64;

/// A slot's group is one byte.
pub const MAX_GROUPS: usize = 255;

/// One node that holds a copy of a group's space.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Member {
    /// Its name with TLS; else empty.
    pub name: String,
    pub host: String,
    /// While it is primary its shard s takes the other groups' follow-ups there plus s.
    pub link_port: u16,
    /// Its shard s serves clients there plus s. 0: not given.
    pub client_port: u16,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Group {
    /// Of every member.
    pub shards: u16,
    pub members: Vec<Member>,
}

/// The move that last gave a slot to its group, and the epoch it was committed at. Zeros: none on record.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Arrival {
    pub by: u64,
    pub epoch: u64,
}

#[derive(Clone)]
pub struct Map {
    pub groups: Vec<Group>,
    pub group_of: [u8; SLOTS],
    pub arrived: [Arrival; SLOTS],
    /// Another one for every move of a slot.
    pub epoch: u64,
}

impl Map {
    /// Consecutive slots to each group, as many as its part of all shards.
    pub fn new(groups: Vec<Group>) -> Result<Map, String> {
        if groups.is_empty() || groups.len() > MAX_GROUPS {
            return Err("cluster: 1 to 255 groups".into());
        }
        let total: usize = groups.iter().map(|g| usize::from(g.shards)).sum();
        let (mut group_of, mut before) = ([0; SLOTS], 0);
        for (i, g) in (0..).zip(&groups) {
            let from = SLOTS * before / total;
            before += usize::from(g.shards);
            group_of[from..SLOTS * before / total].fill(i);
        }
        Ok(Map { groups, group_of, arrived: [Arrival::default(); SLOTS], epoch: 1 })
    }

    /// Over who owns what, not where anyone is.
    pub fn crc(&self) -> u32 {
        folded(&self.group_of, 0, &self.groups)
    }

    /// Over the groups' shards alone: what two nodes that link must agree on, whatever their epochs.
    pub fn shape_crc(&self) -> u32 {
        folded(&(self.groups.len() as u32).to_le_bytes(), 0x5e1f, &self.groups)
    }
}

fn folded(head: &[u8], seed: u64, groups: &[Group]) -> u32 {
    let mut b = head.to_vec();
    b.extend(groups.iter().flat_map(|g| g.shards.to_le_bytes()));
    let h = xxh64(&b, seed);
    (h ^ (h >> 32)) as u32
}

/// A node's place in its cluster.
#[derive(Clone)]
pub struct Home {
    pub map: Arc<Map>,
    pub group: u16,
    pub member: u16,
    /// What is known here of each slot (`slot::SlotState`). The shard that has the slot writes it, and every shard of the
    /// node reads it.
    phases: Arc<[AtomicU8; SLOTS]>,
}

impl Home {
    pub fn new(map: Arc<Map>, group: u16, member: u16) -> Home {
        Home { map, group, member, phases: Arc::new(from_fn(|_| AtomicU8::new(slot::NONE))) }
    }

    pub(crate) fn phase(&self, slot: u16) -> u8 {
        self.phases[usize::from(slot)].load(Relaxed)
    }

    pub(crate) fn set_phase(&self, slot: u16, phase: u8) {
        self.phases[usize::from(slot)].store(phase, Relaxed);
    }

    pub fn me(&self) -> &Member {
        &self.map.groups[usize::from(self.group)].members[usize::from(self.member)]
    }

    /// Only who owns what ever changes: who the groups are is as it was at the start. Whether the map is newer;
    /// one of the same epoch counts too, as in C++.
    pub fn adopt(&mut self, p: &Placement) -> bool {
        let newer = p.epoch > self.map.epoch;
        if p.epoch >= self.map.epoch {
            let mut map = Map::clone(&self.map);
            (map.group_of, map.arrived, map.epoch) = (p.slots, p.arrived, p.epoch);
            self.map = Arc::new(map);
        }
        newer
    }

    pub fn owns(&self, slot: u16) -> bool {
        u16::from(self.map.group_of[usize::from(slot)]) == self.group
    }

    /// The first and the last slot that the group owns; the other way round if none.
    pub fn range(&self) -> (u16, u16) {
        let mine = || (0..SLOTS as u16).filter(|&s| self.owns(s));
        (mine().min().unwrap_or(SLOTS as u16), mine().max().unwrap_or(0))
    }

    /// Whether this node may serve the slot: it is its group's, not on its way, and all of it is here.
    pub fn serves(&self, slot: u16) -> bool {
        self.owns(slot) && self.phase(slot) <= slot::ACTIVE
    }

    /// The result of a request refused because of `slot` (`MovedResult`): who has it, by which map. `leaves_to`: who will.
    pub fn moved(&self, slot: u16, leaves_to: Option<u16>) -> Vec<u8> {
        let group = leaves_to.unwrap_or(self.map.group_of[usize::from(slot)].into());
        let mut b = self.map.epoch.to_le_bytes().to_vec();
        b.extend(group.to_le_bytes());
        b.resize(16, 0);
        b
    }
}

/// `--cluster`: groups separated by ',', a group's members by '|', each `[NAME@]HOST:LINK_PORT:SHARDS[:CLIENT_PORT]`.
pub fn parse(text: &str) -> Result<Vec<Group>, String> {
    text.split(',').map(group).collect()
}

fn group(text: &str) -> Result<Group, String> {
    let mut shards = None;
    let mut members = Vec::new();
    for e in text.split('|') {
        let (name, at) = e.split_once('@').unwrap_or(("", e));
        let f: Vec<&str> = at.split(':').collect();
        let (host, link, n, client) = match f[..] {
            [host, link, n] => (host, link, n, "0"),
            [host, link, n, client] => (host, link, n, client),
            _ => return Err(format!("cluster: expected host:link_port:shards[:client_port], got '{e}'")),
        };
        let (Some(link), Some(n), Some(client)) = (leading(link), leading(n), leading(client)) else {
            return Err(format!("cluster: bad number in '{e}'"));
        };
        let port = |p: u64| u16::try_from(p).ok();
        let n = u16::try_from(n).ok().filter(|n| (1..=MAX_SHARDS).contains(n));
        let (Some(link_port), Some(n), Some(client_port), false) =
            (port(link).filter(|&p| p != 0), n, port(client), host.is_empty())
        else {
            return Err(format!("cluster: bad entry '{e}'"));
        };
        if *shards.get_or_insert(n) != n {
            return Err(format!("cluster: members of one group with different shard counts in '{text}'"));
        }
        members.push(Member { name: name.into(), host: host.into(), link_port, client_port });
    }
    Ok(Group { shards: shards.expect("split gives one at least"), members })
}

/// stoul's reading: leading blanks, a sign, digits, and whatever follows. None: no digit, or too many.
fn leading(v: &str) -> Option<u64> {
    let v = v.trim_start_matches([' ', '\t', '\n', '\x0b', '\x0c', '\r']);
    let (neg, v) = match v.strip_prefix('-') {
        Some(v) => (true, v),
        None => (false, v.strip_prefix('+').unwrap_or(v)),
    };
    let n: u64 = v[..v.bytes().take_while(u8::is_ascii_digit).count()].parse().ok()?;
    Some(if neg { n.wrapping_neg() } else { n })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_group_has_slots_in_proportion_to_its_shards() {
        let m = Map::new(parse("a:1:1,b:2:3|c:3:3:4").unwrap()).unwrap();
        let count = |g| m.group_of.iter().filter(|&&x| x == g).count();
        assert_eq!((count(0), count(1), m.group_of[1023], m.group_of[1024]), (1024, 3072, 0, 1));
        assert_eq!(m.groups[1].members[1].client_port, 4);
    }
}
