//! Follow-ups on their way (docs/TRANSFERS.md): what one object's change has another object run. They are not logged;
//! whatever must survive a crash is in the objects.
//!
//! How many there can be is bounded (docs/FOLLOWUP_INTAKE_DESIGN.md). One follow-up and the answers to it are an
//! exchange: there is at most one of them at a time, and the shard that began the exchange counts it until it ends.

use std::collections::{BTreeMap, VecDeque};
use std::mem::{replace, take};
use std::sync::Arc;

use crate::cluster::{Home, Map};
use crate::id::{ObjectId, SLOTS};
use crate::shard::owner;
use crate::types::FollowUp;
use crate::xnode::{Counted, Data, Links, Tag};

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
    /// L: follow-ups of other groups here before no more are read. 0: any number.
    pub from_links: u64,
}

impl Default for Intake {
    fn default() -> Intake {
        Intake { on: true, window: 64, budget: 1024, from_links: 1024 }
    }
}

crate::gauges! {
    /// C++'s names and values of all this.
    IntakeGauges: emits_now emits_peak intake_wal_gate intake_wal_cap_bytes intake_need_bytes intake_window
    intake_exchange_gate intake_exchange_budget intake_owner_gate intake_link_hold_max intake_gate_open intake_gated
    intake_refused_exchange intake_refused_owner intake_exchanges_live intake_exchanges_live_peak
    intake_exchanges_started intake_exchanges_ended intake_staged_now intake_staged_peak intake_window_outstanding
    intake_window_waits intake_link_held_now intake_link_held_peak intake_link_paused intake_link_pauses
    intake_resume_active intake_resume_owed intake_resume_passes intake_resume_triggers intake_resume_coalesced
    intake_resume_objects
}

/// Who counts an exchange until it ends.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Origin {
    /// The shard of this node that began it.
    Shard(u16),
    /// A shard of another group, by the links.
    Away(Tag),
    /// Another group's, while the links count nothing.
    Nobody,
}

/// A follow-up from `source` to `target`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Item {
    pub(crate) source: ObjectId,
    pub(crate) target: ObjectId,
    pub(crate) what: FollowUp,
    pub(crate) origin: Origin,
    /// The low half of the placement epoch it was decided at; 0 without a cluster.
    pub(crate) epoch: u32,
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
        // An exchange ends only in a message just taken.
        self.items.is_empty() && self.taken == 0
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

/// What a follow-up takes up while it waits here.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Room {
    Free,
    /// In that shard's window.
    Window(u16),
    /// Among the `from_links`.
    Link,
}

/// Between two objects they keep the order they were sent in.
pub struct FollowUps {
    me: u16,
    window: u64,
    home: Option<Home>,
    /// Of each slot, the last epoch at which it went to another group, or may have (AFR-R-67).
    moved: Vec<u32>,
    /// For this shard's objects.
    staged: VecDeque<(Room, Item)>,
    /// Until the map or the slot of their target changes.
    held: Vec<(Room, Item)>,
    peers: Vec<Peer>,
    /// For each shard of another group, what it may have now.
    away: BTreeMap<(u16, u16), VecDeque<Item>>,
    /// Exchanges of other groups that ended here.
    over: Vec<Tag>,
    /// Those not durable yet, with the LSN each waits for, in the order sent. A refund may wait for less than the ones
    /// before it.
    waiting: VecDeque<(u64, Item)>,
    /// This shard's exchanges that other groups have.
    abroad: u64,
    counts: Counts,
    lost: Lost,
}

#[derive(Clone, Copy, Default, Debug)]
pub struct Counts {
    /// Here, wherever they go, but for those held.
    pub now: u64,
    pub peak: u64,
    pub started: u64,
    /// Here, whoever began them. One that left for another group did, until it is back.
    pub ended: u64,
    /// Begun here, not known to have ended, and not in another group.
    live: u64,
    pub live_peak: u64,
    pub staged: u64,
    pub staged_peak: u64,
    /// At other shards that have not begun them.
    pub there: u64,
    pub window_waits: u64,
    /// Taken from links, and waiting here.
    pub from_links: u64,
    pub from_links_peak: u64,
    /// Ever.
    pub held: u64,
    /// From a node that did not know yet that the target is not here.
    pub misrouted: u64,
}

crate::gauges! {
    /// Follow-ups that the links lost; asking their sources again brings them back. `drops_to_resume`, `handoff_drops` and
    /// `uncounted` stay 0.
    Lost "xnode_": retire_purged drops_to_resume tag_drops handoff_drops unbound_purged uncounted
}

impl FollowUps {
    pub fn new(me: u16, shards: u16, window: u64, home: Option<Home>) -> FollowUps {
        FollowUps {
            me,
            window: if window == 0 { u64::MAX } else { window },
            moved: home.as_ref().map_or(Vec::new(), |h| vec![h.map.epoch as u32; SLOTS]),
            home,
            staged: VecDeque::new(),
            held: Vec::new(),
            peers: (0..shards).map(|_| Peer::default()).collect(),
            away: BTreeMap::new(),
            over: Vec::new(),
            waiting: VecDeque::new(),
            abroad: 0,
            counts: Counts::default(),
            lost: Lost::default(),
        }
    }

    /// The first of an exchange, to be sent.
    pub fn begin(&mut self, source: ObjectId, target: ObjectId, what: FollowUp) -> Item {
        self.counts.started += 1;
        self.counts.live += 1;
        self.counts.live_peak = self.counts.live_peak.max(self.live());
        Item { source, target, what, origin: Origin::Shard(self.me), epoch: self.epoch() }
    }

    /// What answers `i`, to be sent.
    pub fn answer(&self, i: &Item, what: FollowUp) -> Item {
        Item { source: i.target, target: i.source, what, origin: i.origin, epoch: self.epoch() }
    }

    fn epoch(&self) -> u32 {
        self.home.as_ref().map_or(0, |h| h.map.epoch as u32)
    }

    /// Exchanges that count against the budget.
    pub fn live(&self) -> u64 {
        self.counts.live + self.abroad
    }

    /// `lsn`: the record it reflects; `durable`: how far the log is. One for this shard need not wait: its record comes
    /// later in the same log, so it never survives without the one before.
    pub fn send(&mut self, i: Item, lsn: u64, durable: u64) {
        self.add(1);
        let here = self.owner(&i) == self.me && self.home.as_ref().is_none_or(|h| h.owns(i.target.slot()));
        if here || lsn <= durable {
            self.route(Room::Free, i);
        } else {
            self.waiting.push_back((lsn, i));
        }
    }

    /// The log is durable up to `lsn`.
    pub fn settle(&mut self, lsn: u64) {
        while self.waiting.front().is_some_and(|(at, _)| *at <= lsn) {
            let (_, i) = self.waiting.pop_front().unwrap();
            self.route(Room::Free, i);
        }
    }

    pub fn arrive(&mut self, from: u16, p: Parcel) {
        self.peers[usize::from(from)].there -= p.taken;
        self.counts.there -= p.taken;
        self.counts.live -= p.ended;
        self.add(p.items.len());
        p.items.into_iter().for_each(|i| self.stage(Room::Window(from), i));
    }

    /// One that came over a link, `tag` naming who sent it.
    pub fn land(&mut self, tag: Tag, d: Data, counted: Counted) {
        let origin = match counted {
            Counted::No => Origin::Nobody,
            Counted::There => Origin::Away(tag),
            Counted::Here => {
                self.counts.live += 1;
                self.counts.ended -= 1;
                Origin::Shard(self.me)
            }
        };
        self.add(1);
        self.counts.from_links += 1;
        self.counts.from_links_peak = self.counts.from_links_peak.max(self.counts.from_links);
        self.route(Room::Link, Item { source: d.source, target: d.target, what: d.what, origin, epoch: d.epoch });
    }

    /// The next one for an object here, to be run now.
    pub fn next(&mut self) -> Option<Item> {
        loop {
            let (mut room, i) = self.staged.pop_front()?;
            self.counts.staged -= 1;
            if let Room::Window(_) = room {
                self.free(room);
                room = Room::Free;
            }
            if !self.current(room, &i) {
                continue;
            }
            let slot = i.target.slot();
            match &self.home {
                Some(h) if !h.owns(slot) => self.route(room, i),
                Some(h) if !h.serves(slot) => self.hold(room, i),
                _ => {
                    self.counts.now -= 1;
                    self.free(room);
                    return Some(i);
                }
            }
        }
    }

    /// Nothing follows this one.
    pub fn end(&mut self, i: &Item) {
        match i.origin {
            Origin::Away(t) => self.over.push(t),
            Origin::Nobody => {}
            Origin::Shard(s) => {
                self.counts.ended += 1;
                if s == self.me {
                    self.counts.live -= 1;
                } else {
                    self.peers[usize::from(s)].ended += 1;
                }
            }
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

    /// Gives the links what they have room for. None: there are none now. Whether there was anything to
    /// do.
    pub fn ship(&mut self, mut links: Option<&mut Links>, now: u64) -> bool {
        let (mut away, mut did) = (take(&mut self.away), false);
        for (&(group, shard), q) in away.iter_mut().filter(|(_, q)| !q.is_empty()) {
            let link = links.as_ref().map_or(0, |l| l.link(group, shard));
            let Some(l) = links.as_mut().filter(|l| l.ready(link)) else {
                // Sent again once the link is up.
                let counted = links.as_ref().is_some_and(|l| l.accounting());
                did = true;
                self.lost.unbound_purged += if counted { q.len() as u64 } else { 0 };
                q.drain(..).for_each(|i| self.discard(Room::Free, &i));
                continue;
            };
            while l.room(link)
                && let Some(i) = q.pop_front()
            {
                did = true;
                let d = Data { source: i.source, target: i.target, what: i.what, epoch: i.epoch };
                match i.origin {
                    Origin::Away(t) if l.push_reply(t, d, now) => self.counts.now -= 1,
                    Origin::Away(_) => {
                        self.lost.tag_drops += 1;
                        self.discard(Room::Free, &i);
                    }
                    Origin::Shard(s) if s != self.me && l.accounting() => {
                        self.lost.drops_to_resume += 1;
                        self.broken("an exchange of another shard at a link", &i);
                    }
                    Origin::Nobody if l.accounting() => {
                        self.lost.uncounted += 1;
                        self.broken("an exchange nobody counts at a link", &i);
                    }
                    _ => {
                        l.push_counted(link, d, now);
                        self.discard(Room::Free, &i);
                    }
                }
            }
        }
        self.away = away;
        for t in self.over.drain(..) {
            links.iter_mut().for_each(|l| l.dispose(t));
        }
        self.reckon(links.as_deref());
        did
    }

    pub fn reckon(&mut self, links: Option<&Links>) {
        self.abroad = links.map_or(0, Links::live);
        self.counts.live_peak = self.counts.live_peak.max(self.live());
    }

    /// Forgets those that a run of another shard counted which is gone; None: this shard's links are, and with them what
    /// they counted.
    pub fn purge(&mut self, tag: Option<Tag>) {
        let gone = |i: &Item| matches!(i.origin, Origin::Away(t) if tag.is_none_or(|g| g == t));
        let mut free = Vec::new();
        let mut keep = |(room, i): &(Room, Item)| {
            let stays = !gone(i);
            free.extend((!stays).then_some(*room));
            stays
        };
        let held = self.held.len();
        self.held.retain(&mut keep);
        let held = held - self.held.len();
        self.staged.retain(&mut keep);
        self.counts.staged = self.staged.len() as u64;
        let mut n = free.len();
        free.into_iter().for_each(|r| self.free(r));
        for q in self.away.values_mut() {
            n += q.len();
            q.retain(|i| !gone(i));
            n -= q.len();
        }
        n += self.waiting.len();
        self.waiting.retain(|(_, i)| !gone(i));
        n -= self.waiting.len();
        self.counts.now -= (n - held) as u64;
        self.lost.retire_purged += n as u64;
    }

    /// A newer map. One more than an epoch ahead may have moved any slot, and back.
    pub fn set_map(&mut self, map: &Arc<Map>) {
        let Some(h) = &mut self.home else { return };
        let was = replace(&mut h.map, map.clone());
        let missed = map.epoch > was.epoch + 1;
        for (slot, at) in self.moved.iter_mut().enumerate() {
            if missed || was.group_of[slot] != map.group_of[slot] {
                *at = map.epoch as u32;
            }
        }
        self.release();
    }

    /// Those held go round again, before all that comes after them.
    fn release(&mut self) {
        let held = take(&mut self.held);
        self.add(held.len());
        held.into_iter().for_each(|(room, i)| self.route(room, i));
    }

    pub fn counts(&self) -> &Counts {
        &self.counts
    }

    pub fn lost(&self) -> Lost {
        self.lost
    }

    pub fn held(&self) -> usize {
        self.held.len()
    }

    fn owner(&self, i: &Item) -> u16 {
        owner(i.target, self.peers.len() as u16)
    }

    /// To where the map says. It is durable, or for an object here.
    fn route(&mut self, room: Room, i: Item) {
        if !self.current(room, &i) {
            return;
        }
        let slot = i.target.slot();
        if let Some(h) = self.home.as_ref().filter(|h| !h.owns(slot)) {
            // Only the node that has the source sends it on: nothing is forwarded twice.
            if room == Room::Link || !h.owns(i.source.slot()) {
                self.counts.misrouted += 1;
                return self.discard(room, &i);
            }
            let group = h.map.group_of[usize::from(slot)];
            let shard = slot % h.map.groups[usize::from(group)].shards;
            return self.away.entry((group.into(), shard)).or_default().push_back(i);
        }
        let to = self.owner(&i);
        if to == self.me {
            return self.stage(room, i);
        }
        self.free(room);
        if let Origin::Away(_) = i.origin {
            self.lost.handoff_drops += 1;
            return self.broken("an exchange of another group for another shard", &i);
        }
        self.peers[usize::from(to)].ready.push_back(i);
    }

    /// Whether the map here is that of its epoch or newer, and neither end has moved since. Else it waits for the map, or
    /// is not wanted: it could overtake, or come after, what the slot's new owner sent.
    fn current(&mut self, room: Room, i: &Item) -> bool {
        let Some(h) = &self.home else { return true };
        if i.epoch > h.map.epoch as u32 {
            self.hold(room, *i);
            return false;
        }
        let stale = [i.source, i.target].iter().any(|id| i.epoch < self.moved[usize::from(id.slot())]);
        if stale {
            self.discard(room, i);
        }
        !stale
    }

    fn hold(&mut self, room: Room, i: Item) {
        self.counts.now -= 1;
        self.counts.held += 1;
        self.held.push((room, i));
    }

    fn discard(&mut self, room: Room, i: &Item) {
        self.counts.now -= 1;
        self.free(room);
        self.end(i);
    }

    fn broken(&mut self, what: &str, i: &Item) {
        eprintln!("snc: shard {}: {what}, dropped", self.me);
        debug_assert!(false, "{what}: {i:?}");
        self.discard(Room::Free, i);
    }

    fn free(&mut self, r: Room) {
        match r {
            Room::Free => {}
            Room::Window(s) => self.peers[usize::from(s)].taken += 1,
            Room::Link => self.counts.from_links -= 1,
        }
    }

    fn stage(&mut self, room: Room, i: Item) {
        self.staged.push_back((room, i));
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
        Item {
            source: ObjectId::new(2, n),
            target,
            what: FollowUp { op: 1, fail_op: 0, len: 16, args: [n; 2] },
            origin: Origin::Shard(0),
            epoch: 0,
        }
    }

    /// A refund decided on an old record, sent behind an answer with a newer one, leaves behind it.
    #[test]
    fn a_refund_keeps_its_place_behind_earlier_ones() {
        let mut q = FollowUps::new(0, 2, 0, None);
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

    /// Three shards that send, read and run in any order: from one to another follow-ups keep their order, no more than
    /// the window are at another, and each shard hears of every one of its exchanges that ended.
    #[test]
    fn order_and_counts_hold_in_any_order_of_turns() {
        let mut x = 88172645463325252u64;
        let mut below = |n: u64| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 33) % n
        };
        let ids: Vec<_> =
            (0..3).map(|s| (0..).map(|n| ObjectId::new(1, n)).find(|&id| owner(id, 3) == s).unwrap()).collect();
        for window in [1, 2, 5] {
            let mut q: Vec<_> = (0..3).map(|s| FollowUps::new(s, 3, window, None)).collect();
            let mut rings = [const { [const { VecDeque::new() }; 3] }; 3];
            let (mut n, mut lsn, mut durable, mut last) = (0, [0; 3], [0; 3], [[0; 3]; 3]);
            for step in 0..300_000 {
                let (a, b) = (below(3) as usize, below(3) as usize);
                let ending = step > 250_000;
                match below(8) {
                    0..2 if !ending && q[a].live() < 20 => {
                        (n, lsn[a]) = (n + 1, lsn[a] + 1);
                        let i = q[a].begin(ids[a], ids[b], FollowUp { op: 1, fail_op: 0, len: 16, args: [n, 0] });
                        q[a].send(i, lsn[a], durable[a]);
                    }
                    2 => {
                        durable[a] = lsn[a];
                        q[a].settle(lsn[a]);
                    }
                    3 if a != b => rings[a][b].extend(Some(q[a].parcel(b as u16)).filter(|p| !p.is_empty())),
                    4 => {
                        if let Some(p) = rings[a][b].pop_front() {
                            q[b].arrive(a as u16, p);
                        }
                    }
                    5.. => {
                        let Some(i) = q[a].next() else { continue };
                        let [n, answers] = i.what.args;
                        let from = usize::from(owner(i.source, 3));
                        if answers == 0 {
                            assert!(last[from][a] < n, "{n} overtaken");
                            last[from][a] = n;
                        }
                        if below(3) == 0 {
                            q[a].end(&i);
                        } else {
                            let what = FollowUp { args: [n, 1], ..i.what };
                            lsn[a] += 1;
                            q[a].send(Item { source: i.target, target: i.source, what, ..i }, lsn[a], durable[a]);
                        }
                    }
                    _ => {}
                }
                assert!(q[a].counts().there <= 2 * window && q[a].staged.len() as u64 == q[a].counts().staged);
            }
            for q in &q {
                let c = q.counts();
                assert_eq!([c.now, q.live(), c.there, c.staged], [0; 4], "{c:?}");
            }
            assert!(n > 1000);
        }
    }

    /// Whatever arrives, leaves, is purged or finds its slot gone, what is counted here is what is here, and every
    /// exchange that began ends.
    #[test]
    fn the_counts_are_what_is_here_under_any_maps() {
        let mut x = 0x9e3779b97f4a7c15u64;
        let mut below = |n: u64| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 33) % n
        };
        let groups = || crate::cluster::parse("a:1:2,b:1:1").unwrap();
        let map = |epoch, group_of: [u8; SLOTS]| Arc::new(Map { epoch, group_of, ..Map::new(groups()).unwrap() });
        let ids: Vec<_> = (1..40).map(|n| ObjectId::new(1, n)).collect();
        let mut now = Map::new(groups()).unwrap().group_of;
        // The other shard here may be a map behind.
        let mut maps = vec![map(1, now)];
        let mut q: Vec<_> =
            (0..2).map(|s| FollowUps::new(s, 2, 3, Some(Home { map: maps[0].clone(), group: 0, member: 0 }))).collect();
        let mut at = [0, 0];
        let ([mut stale, mut ran, mut purged], mut held) = ([0; 3], 0);
        for step in 0..400_000 {
            let s = below(2) as usize;
            let o = 1 - s;
            let (a, b) = (ids[below(39) as usize], ids[below(39) as usize]);
            let what = FollowUp { op: 1, fail_op: 0, len: 16, args: [0; 2] };
            let tag = Tag { link: 0, member: below(2) as u16, serial: 0 };
            let ending = step > 390_000;
            let owns =
                |q: &FollowUps, id: ObjectId| owner(id, 2) == s as u16 && q.home.as_ref().unwrap().owns(id.slot());
            match below(12) {
                0..2 if !ending && a != b && owns(&q[s], a) && !owns(&q[s], b) => {
                    let i = q[s].begin(a, b, what);
                    q[s].send(i, step, step - 50 * below(2));
                }
                2..4 if !ending && owner(b, 2) == s as u16 => {
                    let epoch = (maps.len() as u64 + 1 - below(3)).max(1) as u32;
                    let counted = if below(9) == 0 && q[s].counts.ended != 0 { Counted::Here } else { Counted::There };
                    if now[usize::from(a.slot())] == 1 {
                        q[s].land(tag, Data { source: a, target: b, what, epoch }, counted);
                    }
                }
                4 => q[s].settle(step),
                5 => {
                    let p = q[s].parcel(o as u16);
                    q[o].arrive(s as u16, p);
                }
                6 if below(20) == 0 => {
                    let before = q[s].lost.retire_purged;
                    q[s].purge((below(2) == 0).then_some(tag));
                    purged += q[s].lost.retire_purged - before;
                }
                7 if below(50) == 0 && !ending => {
                    now[usize::from(a.slot())] ^= 1;
                    maps.push(map(maps.len() as u64 + 1, now));
                }
                8 if at[s] + 1 < maps.len() && below(20) == 0 => {
                    at[s] = if below(3) == 0 { maps.len() - 1 } else { at[s] + 1 };
                    q[s].set_map(&maps[at[s]]);
                }
                9 => {
                    q[s].ship(None, 0);
                    q[s].over.clear();
                }
                10.. => {
                    let before = q[s].counts.staged;
                    if let Some(i) = q[s].next() {
                        ran += 1;
                        assert!(owns(&q[s], i.target) && i.epoch <= q[s].epoch());
                        if below(2) == 0 {
                            q[s].end(&i);
                        } else {
                            let i = q[s].answer(&i, what);
                            q[s].send(i, step, step);
                        }
                    } else {
                        stale += before;
                    }
                }
                _ => {}
            }
            let (c, f) = (q[s].counts, &q[s]);
            held = held.max(f.held.len());
            let ready = f.peers.iter().map(|p| p.ready.len()).chain(f.away.values().map(VecDeque::len));
            assert_eq!(c.now, (f.staged.len() + f.waiting.len() + ready.sum::<usize>()) as u64);
            assert_eq!(c.staged, f.staged.len() as u64);
            let links = f.staged.iter().chain(&f.held).filter(|(r, _)| *r == Room::Link);
            assert_eq!(c.from_links, links.count() as u64);
        }
        for turn in 0..1000 {
            for s in 0..2 {
                q[s].set_map(&map(maps.len() as u64 + 1, now));
                q[s].settle(u64::MAX);
                q[s].ship(None, 0);
                while let Some(i) = q[s].next() {
                    q[s].end(&i);
                }
                let p = q[s].parcel(1 - s as u16);
                q[1 - s].arrive(s as u16, p);
            }
            assert!(turn < 999 || q.iter().all(|q| q.live() == 0 && q.counts.there == 0 && q.counts.now == 0));
        }
        assert!(stale > 100 && ran > 1000 && purged > 100 && held > 10, "{stale} {ran} {purged} {held}");
    }
}
