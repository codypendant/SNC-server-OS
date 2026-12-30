//! What a primary tells the witnesses, and what their answers allow it (docs/SYNC_READINESS.md,
//! docs/AFR_PRIMARY_LEASE_DESIGN.md 5; tools/snc_server.cpp's main loop). `Talk` decides and does nothing itself.

use std::sync::atomic::{
    AtomicBool, AtomicU64,
    Ordering::{Acquire, Relaxed, Release},
};

/// What the witnesses hold for this primary: terms, each plus one; 0 for none.
#[derive(Default)]
pub struct Held {
    /// They name this node the primary of it.
    named: AtomicU64,
    /// And it is NOT READY, so they promote nobody.
    alone: AtomicU64,
    /// There are witnesses.
    pub asked: AtomicBool,
    /// A standby asks for a seed.
    pub seed_wanted: AtomicBool,
}

impl Held {
    pub fn name(&self, term: u64) {
        self.named.store(term + 1, Release);
    }

    /// NOT READY names it too. False: that may end from now on.
    pub fn alone(&self, term: u64, yes: bool) {
        self.alone.store(if yes { term + 1 } else { 0 }, Release);
    }

    pub fn withdraw(&self) {
        self.alone.store(0, Release);
        self.named.store(0, Release);
    }

    pub fn is_named(&self, term: u64) -> bool {
        self.named.load(Acquire) == term + 1
    }

    pub fn is_alone(&self, term: u64) -> bool {
        self.alone.load(Acquire) == term + 1
    }

    /// Nobody is promoted while a standby has only a part of a seed: they are NOT READY first.
    pub(crate) fn lets_seed(&self, term: u64) -> bool {
        let yes = !self.asked.load(Relaxed) || self.is_alone(term);
        self.seed_wanted.fetch_or(!yes, Relaxed);
        yes
    }
}

/// The shards of a primary, together.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Seen {
    /// Every link is up, and no shard is without its standby.
    pub healthy: bool,
    /// Every shard's standby holds all that is durable here, shown on the link it has now.
    pub ready: bool,
    /// A shard waits for leave to go on without its standby.
    pub blocked: bool,
    /// A standby came back without what it had acknowledged.
    pub regressed: bool,
    /// A seed is asked for.
    pub seed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Why {
    Blocked,
    Regressed,
    Seed,
    /// What is on record, this process does not know.
    Unknown,
}

/// A request to the witnesses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Ask {
    NotReady { why: Why, after: u64 },
    Ready { after: u64 },
}

/// What they answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Heard {
    Nothing,
    Ok(u64),
    /// NOT READY at that version, but they do not name this node.
    Unnamed(u64),
    /// NOT READY refused: they were READY since that version, which this process did not know.
    ReadySince(u64),
    /// READY refused: a later NOT READY is on record.
    NotReadySince,
    /// Another primary has the group.
    Replaced,
    No,
}

/// What is to be done about an answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Did {
    Nothing,
    /// NOT READY is on record from this version on.
    NotReady(u64),
    /// READY is.
    Ready,
    /// That NOT READY is one it already had.
    Old(u64),
    /// READY needs a new NOT READY first.
    Again,
    Withdraw,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Talk {
    /// The witnesses are READY once this primary has said so.
    settled: bool,
    /// Its writes wait for the standby, under a NOT READY of their own.
    waits: bool,
    /// NOT READY is surely on record: nothing was asked since that could end it.
    pub(crate) not_ready: bool,
    /// The NOT READY that its READY names; 0: none.
    base: u64,
    /// The newest that this process was answered, never forgotten.
    newest: u64,
    /// The newest version of any kind.
    known: u64,
}

impl Talk {
    /// It was promoted: they are NOT READY, at a version it does not know.
    pub fn promoted(&mut self) {
        *self = Talk { not_ready: true, newest: self.newest, known: self.known, ..Talk::default() };
    }

    /// It starts with that NOT READY on record; 0: with none that it knows. `known`: the newest version of any kind.
    pub fn started(not_ready: u64, known: u64) -> Talk {
        let known = known.max(not_ready);
        Talk { not_ready: not_ready != 0, base: not_ready, newest: not_ready, known, ..Talk::default() }
    }

    pub fn newest(&self) -> u64 {
        self.newest
    }

    /// `seen` is newer than the last answer.
    pub fn next(&mut self, seen: Seen) -> Option<Ask> {
        if self.waits && seen.healthy {
            (self.waits, self.settled) = (false, false);
        }
        let why = match () {
            _ if self.waits => None,
            _ if seen.blocked => Some(Why::Blocked),
            _ if seen.regressed && !self.not_ready => Some(Why::Regressed),
            _ if seen.seed && !self.not_ready => Some(Why::Seed),
            _ if !self.settled && self.base == 0 => Some(Why::Unknown),
            _ => None,
        };
        if let Some(why) = why {
            // It may be chosen although the answer is lost, and later than a READY that names an older one.
            (self.settled, self.base) = (false, 0);
            return Some(Ask::NotReady { why, after: self.known });
        }
        let ready = !self.settled && !self.waits && seen.healthy && seen.ready && !seen.blocked && !seen.regressed;
        ready.then(|| {
            self.not_ready = false; // likewise
            Ask::Ready { after: self.base }
        })
    }

    pub fn heard(&mut self, asked: Ask, heard: Heard) -> Did {
        match (asked, heard) {
            (_, Heard::Replaced) => {
                self.settled = true;
                Did::Withdraw
            }
            (Ask::NotReady { .. }, Heard::ReadySince(v) | Heard::Unnamed(v)) => {
                self.known = self.known.max(v);
                Did::Nothing
            }
            (Ask::NotReady { why, .. }, Heard::Ok(v)) => {
                self.known = self.known.max(v);
                if v <= self.newest {
                    return Did::Old(v);
                }
                (self.newest, self.base, self.not_ready) = (v, v, true);
                self.waits = why == Why::Blocked;
                Did::NotReady(v)
            }
            (Ask::Ready { after }, Heard::Ok(v)) if v > after => {
                self.known = self.known.max(v);
                self.settled = true;
                Did::Ready
            }
            (Ask::Ready { .. }, Heard::NotReadySince) => {
                self.base = 0;
                Did::Again
            }
            _ => Did::Nothing,
        }
    }
}

#[cfg(test)]
mod model;
