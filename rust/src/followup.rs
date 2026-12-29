//! Follow-ups on their way (docs/TRANSFERS.md): what one object's change has another object run. They are not logged;
//! whatever must survive a crash is in the objects.
//!
//! How many there can be is bounded (docs/FOLLOWUP_INTAKE_DESIGN.md). One follow-up and the answers to it are an
//! exchange: there is at most one of them at a time, and the shard that began the exchange counts it until it ends.

use std::collections::VecDeque;
use std::mem::take;

use crate::id::ObjectId;
use crate::shard::owner;
use crate::types::FollowUp;

/// The limits of `docs/FOLLOWUP_INTAKE_DESIGN.md`.
#[derive(Clone, Copy)]
pub struct Intake {
    /// Whether a follow-up waits for room in the log (H), an exchange for its budget (X), and whether the owner of an
    /// object refuses what other shards send it while its own follow-ups are many.
    pub on: bool,
    /// W: follow-ups one shard has at another that has not begun them. 0: any number.
    pub window: u64,
    /// X: exchanges a shard has under way before it refuses to begin another.
    pub budget: u64,
}

impl Default for Intake {
    fn default() -> Intake {
        Intake { on: true, window: 64, budget: 1024 }
    }
}

crate::gauges! {
    /// C++'s names and values of all this.
    IntakeGauges: emits_now emits_peak intake_wal_gate intake_wal_cap_bytes intake_need_bytes intake_window
    intake_exchange_gate intake_exchange_budget intake_owner_gate intake_link_hold_max intake_gate_open intake_gated
    intake_refused_exchange intake_refused_owner intake_exchanges_live intake_exchanges_live_peak
    intake_exchanges_started intake_exchanges_ended intake_staged_now intake_staged_peak intake_window_outstanding
    intake_window_waits intake_resume_active intake_resume_passes intake_resume_triggers intake_resume_objects
}

/// A follow-up from `source` to `target`, in an exchange that shard `origin` began.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Item {
    pub(crate) source: ObjectId,
    pub(crate) target: ObjectId,
    pub(crate) what: FollowUp,
    pub(crate) origin: u16,
}

impl Item {
    pub fn target(&self) -> ObjectId {
        self.target
    }
}

/// What one shard sends another.
#[derive(Default, Debug)]
pub struct Parcel {
    pub items: Vec<Item>,
    /// Follow-ups of the receiver that the sender has begun since it last said so.
    taken: u64,
    /// Exchanges of the receiver that ended at the sender since.
    ended: u64,
}

impl Parcel {
    pub fn is_empty(&self) -> bool {
        self.items.is_empty() && self.taken == 0 && self.ended == 0
    }
}

#[derive(Default)]
struct Peer {
    /// What it may have now.
    ready: VecDeque<Item>,
    /// What it has and has not begun.
    there: u64,
    /// To be told with the next parcel.
    taken: u64,
    ended: u64,
}

/// Between two objects they keep the order they were sent in.
pub struct FollowUps {
    me: u16,
    window: u64,
    /// For this shard's objects, with the shard each came from.
    staged: VecDeque<(u16, Item)>,
    peers: Vec<Peer>,
    /// Those not durable yet, with the LSN each waits for, in the order sent. A refund may wait for less than the ones
    /// before it.
    waiting: VecDeque<(u64, Item)>,
    counts: Counts,
}

#[derive(Clone, Copy, Default, Debug)]
pub struct Counts {
    /// Here, wherever they go.
    pub now: u64,
    pub peak: u64,
    pub started: u64,
    /// Here, whoever began them.
    pub ended: u64,
    /// Begun here and not known to have ended.
    pub live: u64,
    pub live_peak: u64,
    pub staged: u64,
    pub staged_peak: u64,
    /// At other shards that have not begun them.
    pub there: u64,
    pub window_waits: u64,
}

impl FollowUps {
    pub fn new(me: u16, shards: u16, window: u64) -> FollowUps {
        let peers = (0..shards).map(|_| Peer::default()).collect();
        let window = if window == 0 { u64::MAX } else { window };
        FollowUps { me, window, staged: VecDeque::new(), peers, waiting: VecDeque::new(), counts: Counts::default() }
    }

    /// The first of an exchange; `lsn` and `durable` as for `send`.
    pub fn begin(&mut self, source: ObjectId, target: ObjectId, what: FollowUp, lsn: u64, durable: u64) {
        self.counts.started += 1;
        self.counts.live += 1;
        self.counts.live_peak = self.counts.live_peak.max(self.counts.live);
        self.send(Item { source, target, what, origin: self.me }, lsn, durable);
    }

    /// `lsn`: the record it reflects; `durable`: how far the log is. One for this shard need not wait: its record comes
    /// later in the same log, so it never survives without the one before.
    pub fn send(&mut self, i: Item, lsn: u64, durable: u64) {
        self.add(1);
        let to = owner(i.target, self.peers.len() as u16);
        if to == self.me {
            self.stage(self.me, i);
        } else if lsn <= durable {
            self.peers[usize::from(to)].ready.push_back(i);
        } else {
            self.waiting.push_back((lsn, i));
        }
    }

    /// The log is durable up to `lsn`.
    pub fn settle(&mut self, lsn: u64) {
        while self.waiting.front().is_some_and(|(at, _)| *at <= lsn) {
            let (_, i) = self.waiting.pop_front().unwrap();
            let to = owner(i.target, self.peers.len() as u16);
            self.peers[usize::from(to)].ready.push_back(i);
        }
    }

    pub fn arrive(&mut self, from: u16, p: Parcel) {
        self.peers[usize::from(from)].there -= p.taken;
        self.counts.there -= p.taken;
        self.counts.live -= p.ended;
        self.add(p.items.len());
        p.items.into_iter().for_each(|i| self.stage(from, i));
    }

    /// The next one for an object here, to be run now.
    pub fn next(&mut self) -> Option<Item> {
        let (from, i) = self.staged.pop_front()?;
        self.counts.now -= 1;
        self.counts.staged -= 1;
        if from != self.me {
            self.peers[usize::from(from)].taken += 1;
        }
        Some(i)
    }

    /// Nothing follows this one.
    pub fn end(&mut self, i: &Item) {
        self.counts.ended += 1;
        if i.origin == self.me {
            self.counts.live -= 1;
        } else {
            self.peers[usize::from(i.origin)].ended += 1;
        }
    }

    pub fn parcel(&mut self, shard: u16) -> Parcel {
        let p = &mut self.peers[usize::from(shard)];
        let n = p.ready.len().min((self.window - p.there) as usize);
        self.counts.window_waits += u64::from(n < p.ready.len());
        p.there += n as u64;
        self.counts.there += n as u64;
        self.counts.now -= n as u64;
        Parcel { items: p.ready.drain(..n).collect(), taken: take(&mut p.taken), ended: take(&mut p.ended) }
    }

    pub fn counts(&self) -> &Counts {
        &self.counts
    }

    fn stage(&mut self, from: u16, i: Item) {
        self.staged.push_back((from, i));
        self.counts.staged += 1;
        self.counts.staged_peak = self.counts.staged_peak.max(self.counts.staged);
    }

    fn add(&mut self, n: usize) {
        self.counts.now += n as u64;
        self.counts.peak = self.counts.peak.max(self.counts.now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(n: u64) -> Item {
        let target = (n..).map(|n| ObjectId::new(1, n)).find(|&id| owner(id, 2) == 1).unwrap();
        Item { source: ObjectId::new(2, n), target, what: FollowUp { op: 1, fail_op: 0, args: [n; 2] }, origin: 0 }
    }

    /// A refund decided on an old record, sent behind an answer with a newer one, leaves behind it.
    #[test]
    fn a_refund_keeps_its_place_behind_earlier_ones() {
        let mut q = FollowUps::new(0, 2, 0);
        q.send(item(1), 9, 3);
        q.send(item(2), 5, 3);
        q.send(item(3), 10, 3);
        for (durable, leave) in [(8, vec![]), (9, vec![item(1), item(2)]), (10, vec![item(3)])] {
            q.settle(durable);
            assert_eq!(q.parcel(1).items, leave, "durable up to {durable}");
        }
        q.send(item(4), 10, 10);
        assert_eq!(q.parcel(1).items, [item(4)]);
    }
}
