//! Two groups with two members each, and between them connections that are slow, frozen in one direction, cut, or whose
//! end learns of it late. Any node may stop, be paused, wait for its standby, or lose its place to the other member. The
//! counts are compared with what really lies at the other node and on the way.

use std::collections::{BTreeSet, VecDeque};

use super::*;
use crate::cluster::parse;

const BEAT: u64 = 100 * MS;
const DEAD: u64 = 1000 * MS;
const RELEASE: u64 = 3000 * MS;

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 33) % n
    }

    fn one_in(&mut self, n: u64) -> bool {
        self.below(n) == 0
    }
}

type Run = (usize, u64);

/// A connection, and what is on the way in it: the Hello or whole frames there, the answer back.
struct Wire {
    from: Run,
    to: usize,
    /// Once it was accepted.
    taken: Option<(u64, usize)>,
    there: VecDeque<Vec<u8>>,
    back: VecDeque<Vec<u8>>,
    /// Which ends are still open.
    open: (bool, bool),
    /// Until when nothing arrives there, and back.
    frozen: (u64, u64),
}

struct Work {
    tag: Tag,
    of: Run,
    id: u64,
}

struct Node {
    links: Option<Links>,
    run: u64,
    /// Nothing runs until then.
    paused: u64,
    /// The dial under way, and when it gives up.
    dial: Option<(u16, u64)>,
    /// What it has of others.
    work: Vec<Work>,
    /// Its own exchanges that have not ended.
    open: BTreeSet<u64>,
    resume: bool,
    /// Those that the other side dropped for reasons of its own: it is on this node to ask again.
    dropped: BTreeSet<u64>,
    /// The debt of each member when last seen in quarantine.
    debt: [Option<u64>; 2],
}

struct Sim {
    rng: Rng,
    now: u64,
    map: Map,
    nodes: Vec<Node>,
    wires: Vec<Wire>,
    next: u64,
    /// The last counted frame that each run got from each run.
    last: Vec<(Run, Run, u64)>,
    total: Counters,
    /// Broken on purpose.
    bug: Bug,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Bug {
    None,
    /// The SYNC goes before what waits for the socket.
    SyncFirst,
    /// A SYNC for an older connection counts.
    AnySync,
    /// A member's older connection stays.
    KeepOld,
    /// An answer that cannot go is forgotten, and nobody told.
    NoEnd,
    /// Nobody asks again after the first END.
    NoResume,
}

fn group(n: usize) -> u16 {
    n as u16 / 2
}

impl Sim {
    fn new(seed: u64, bug: Bug) -> Sim {
        let node = || Node {
            links: None,
            run: 0,
            paused: 0,
            dial: None,
            work: Vec::new(),
            open: BTreeSet::new(),
            resume: false,
            dropped: BTreeSet::new(),
            debt: [None; 2],
        };
        let mut s = Sim {
            rng: Rng(seed),
            now: 5000 * MS,
            map: Map::new(parse("a:1:1|b:1:1,c:1:1|d:1:1").unwrap()).unwrap(),
            nodes: (0..4).map(|_| node()).collect(),
            wires: Vec::new(),
            next: 0,
            last: Vec::new(),
            total: Counters::default(),
            bug,
        };
        s.start(0, false);
        s.start(2, false);
        s
    }

    /// A new run; `again`: in the same process.
    fn start(&mut self, n: usize, again: bool) {
        let before = self.nodes[n].links.take().filter(|_| again);
        self.stop(n);
        let x = &mut self.nodes[n];
        x.run += 1 + self.rng.below(2);
        let times = Times { beat: BEAT, dead: DEAD, release: RELEASE };
        let (group, member) = (group(n), n as u16 % 2);
        let me = Me { group, shard: 0, member, incarnation: x.run, accounting: true, times };
        let mut l = Links::new(&self.map, me, before.as_ref());
        l.counters = Counters::default();
        l.listens();
        x.links = Some(l);
        x.resume = true;
    }

    fn count_up(&mut self, n: usize) {
        if let Some(l) = &mut self.nodes[n].links {
            let all = take(&mut l.counters);
            macro_rules! add { ($($f:ident)*) => { $(self.total.$f += all.$f;)* } }
            add!(bindings syncs_exact syncs_stale bind_mismatch ends_received replies_returned dispositions stale_tags
                 end_underflow held_underflow debt_increases q_in_down q_blocked q_not_bound quarantine_out_resets
                 retirements silence_closes out_resets steers fenced m_conflicts sync_r_anomalies ignored_frames);
        }
    }

    fn stop(&mut self, n: usize) {
        self.count_up(n);
        let run = (n, self.nodes[n].run);
        for w in &mut self.wires {
            if w.from == run {
                w.open.0 = false;
            }
            if w.to == n && w.taken.is_none_or(|t| t.0 == run.1) {
                w.open.1 = false;
            }
        }
        let x = &mut self.nodes[n];
        (x.links, x.dial, x.paused, x.debt) = (None, None, 0, [None; 2]);
        x.work.clear();
    }

    fn done(&mut self, n: usize) {
        let todo = self.nodes[n].links.as_mut().unwrap().todo();
        for d in todo {
            let run = self.nodes[n].run;
            match d {
                Do::Dial { member, .. } => self.nodes[n].dial = Some((member, self.now + DEAD)),
                Do::Hang { reset, .. } => {
                    let lost = reset && self.rng.one_in(2);
                    let w = self.wires.iter_mut().find(|w| w.from == (n, run) && w.open.0).expect("there is one");
                    w.open.0 = false;
                    if lost {
                        w.there.clear();
                    }
                }
                Do::Close { conn, .. } => {
                    if self.bug != Bug::KeepOld {
                        self.took(n, conn).open.1 = false;
                    }
                }
                Do::Answer { conn, answer } => self.took(n, conn).back.push_back(answer.to_vec()),
                Do::Purge(t) => self.nodes[n].work.retain(|w| w.tag != t),
            }
        }
    }

    fn took(&mut self, n: usize, conn: usize) -> &mut Wire {
        let run = self.nodes[n].run;
        self.wires.iter_mut().find(|w| w.to == n && w.taken == Some((run, conn)) && w.open.1).expect("there is one")
    }

    /// One turn of a node's shard.
    fn turn(&mut self, n: usize, ending: bool) {
        let now = self.now;
        if self.nodes[n].links.is_none() || self.nodes[n].paused > now {
            return;
        }
        let run = self.nodes[n].run;
        if let Some((member, until)) = self.nodes[n].dial {
            let to = usize::from(2 * (1 - group(n)) + member);
            let cut = self.rng.one_in(20) && !ending;
            if self.nodes[to].links.is_none() || until <= now {
                self.nodes[n].dial = None;
                self.nodes[n].links.as_mut().unwrap().disconnected(0, now);
            } else if !cut {
                self.nodes[n].dial = None;
                let (there, back) = (VecDeque::new(), VecDeque::new());
                let (from, open, frozen) = ((n, run), (true, true), (0, 0));
                self.wires.push(Wire { from, to, taken: None, there, back, open, frozen });
                let conn = self.rng.below(u64::MAX) + 1;
                self.nodes[n].links.as_mut().unwrap().connected(0, conn, now);
            }
        }
        for i in 0..self.wires.len() {
            self.read(n, i);
        }
        for i in 0..self.wires.len() {
            self.hear_back(n, i);
        }
        self.nodes[n].links.as_mut().unwrap().tick(now, |_| false);
        self.done(n);
        self.nodes[n].resume |= self.nodes[n].links.as_mut().unwrap().resume();
        self.work(n, ending);
        let l = self.nodes[n].links.as_mut().unwrap();
        let waiting = l.unsent(0).len();
        l.settle(now);
        if self.bug == Bug::SyncFirst && waiting.is_multiple_of(FRAME) && waiting != 0 {
            let o = l.out_mut(0).unwrap();
            let (off, all) = (o.off, o.unsent.len());
            if u32_at(&o.unsent[all - FRAME + 40..], 0) >> 8 & 0xff == SYNC.into() {
                o.unsent[off..].rotate_right(FRAME);
            }
        }
        self.write(n);
        self.holds(n);
        self.count_up(n);
    }

    /// What arrived at `n` on a wire.
    fn read(&mut self, n: usize, i: usize) {
        let (now, run) = (self.now, self.nodes[n].run);
        let w = &mut self.wires[i];
        if w.to != n || !w.open.1 || w.frozen.0 > now {
            return;
        }
        if w.taken.is_none() {
            w.taken = Some((run, self.nodes[n].links.as_mut().unwrap().accepted(now)));
        }
        let (_, conn) = w.taken.unwrap();
        for _ in 0..self.rng.below(6) {
            let w = &mut self.wires[i];
            if !w.open.1 {
                return;
            }
            let Some(m) = w.there.pop_front() else {
                if !w.open.0 {
                    w.open.1 = false;
                    self.nodes[n].links.as_mut().unwrap().closed(conn);
                }
                return;
            };
            let from = w.from;
            let l = self.nodes[n].links.as_mut().unwrap();
            l.heard(conn, now);
            let Some(f) = m.first_chunk::<FRAME>() else {
                assert!(l.hello(conn, &m, now));
                self.done(n);
                continue;
            };
            let (before, exact) = (l.counters.ends_received, l.counters.syncs_exact);
            if let (Bug::AnySync, Frame::Sync { received, held, .. }) = (self.bug, Frame::decode(f)) {
                let h = l.taken[conn].as_ref().unwrap().from.unwrap();
                let o = l.out(0).map(|o| (o.conn, o.seq));
                o.into_iter().for_each(|(conn, seq)| l.sync(&h, conn, seq, received, held));
            } else if let Some((tag, d, counted)) = l.frame(conn, f, now) {
                let id = d.what.args[0];
                if counted == Counted::Here {
                    self.nodes[n].open.remove(&id);
                } else {
                    self.in_order((n, run), from, d.what.args[1]);
                    self.nodes[n].work.push(Work { tag, of: from, id });
                }
            }
            if self.bug == Bug::NoResume {
                let l = self.nodes[n].links.as_mut().unwrap();
                l.resume &= l.counters.ends_received == before;
            }
            let was = self.nodes[n].links.as_ref().unwrap().counters.syncs_exact;
            self.done(n);
            let alive = self.nodes[from.0].links.is_some() && self.nodes[from.0].run == from.1;
            let whole = self.wires.iter().any(|w| w.from == (n, run) && w.open == (true, true));
            if was != exact && alive && whole && self.wires[i].open.0 {
                let (count, truth) = self.truth(n, from.0 % 2);
                assert_eq!(count, truth, "after a SYNC");
            }
        }
    }

    fn in_order(&mut self, at: Run, from: Run, no: u64) {
        match self.last.iter_mut().find(|l| (l.0, l.1) == (at, from)) {
            Some(l) => {
                assert!(l.2 < no, "a frame came after a later one");
                l.2 = no;
            }
            None => self.last.push((at, from, no)),
        }
    }

    fn hear_back(&mut self, n: usize, i: usize) {
        let w = &mut self.wires[i];
        if w.from != (n, self.nodes[n].run) || !w.open.0 || w.frozen.1 > self.now {
            return;
        }
        let l = self.nodes[n].links.as_mut().unwrap();
        match w.back.pop_front() {
            Some(a) => {
                let cut = 1 + self.rng.below(31) as usize;
                l.answered(0, &a[..cut], self.now);
                l.answered(0, &a[cut..], self.now);
            }
            None if !w.open.1 => {
                w.open.0 = false;
                l.disconnected(0, self.now);
            }
            None => {}
        }
        self.done(n);
    }

    fn write(&mut self, n: usize) {
        let run = self.nodes[n].run;
        let Some(w) = self.wires.iter_mut().find(|w| w.from == (n, run) && w.open.0) else { return };
        let l = self.nodes[n].links.as_mut().unwrap();
        while w.there.len() < 12 && !l.unsent(0).is_empty() {
            let whole = if l.unsent(0).len() % FRAME == HELLO % FRAME { HELLO } else { FRAME };
            w.there.push_back(l.unsent(0)[..whole].to_vec());
            l.sent(0, whole);
        }
    }

    /// The shard: begins exchanges, and ends or answers those of others.
    fn work(&mut self, n: usize, ending: bool) {
        let now = self.now;
        if !ending && self.nodes[n].open.len() < 30 && self.rng.one_in(3) {
            self.next += 1;
            let id = self.next;
            self.nodes[n].open.insert(id);
            self.ask(n, id);
        }
        if self.nodes[n].resume && self.nodes[n].links.as_ref().unwrap().ready(0) {
            self.nodes[n].resume = false;
            for id in self.nodes[n].open.clone() {
                self.ask(n, id);
            }
        }
        if ending && self.nodes[n].links.as_ref().unwrap().ready(0) {
            for id in take(&mut self.nodes[n].dropped) {
                self.ask(n, id);
            }
        }
        for _ in 0..self.rng.below(8) {
            let some = self.nodes[n].work.len() as u64;
            if some == 0 {
                break;
            }
            let w = self.nodes[n].work.swap_remove(self.rng.below(some) as usize);
            let what = FollowUp { op: 2, fail_op: 0, len: 16, args: [w.id, 0] };
            let d = Data { source: ObjectId::NULL, target: ObjectId::NULL, what, epoch: 1 };
            let answers = ending || !self.rng.one_in(3);
            if !answers {
                self.nodes[w.of.0].dropped.insert(w.id);
            }
            let l = self.nodes[n].links.as_mut().unwrap();
            if !(answers && l.push_reply(w.tag, d, now)) && self.bug != Bug::NoEnd {
                l.dispose(w.tag);
            }
        }
    }

    fn ask(&mut self, n: usize, id: u64) {
        let l = self.nodes[n].links.as_mut().unwrap();
        if l.ready(0) && l.room(0) {
            self.next += 1;
            let what = FollowUp { op: 1, fail_op: 0, len: 16, args: [id, self.next] };
            l.push_counted(0, Data { source: ObjectId::NULL, target: ObjectId::NULL, what, epoch: 1 }, self.now);
        }
    }

    /// What `n` counts at a member, and what of that really is there or may still arrive, there or back.
    fn truth(&self, n: usize, member: usize) -> (u64, u64) {
        let (x, to) = (&self.nodes[n], usize::from(1 - group(n)) * 2 + member);
        let (l, other) = (x.links.as_ref().unwrap(), &self.nodes[to]);
        let (me, its) = ((n, x.run), (to, l.links[0].members[member].incarnation));
        let count = l.links[0].members[member].count;
        let mut truth = 0;
        for w in self.wires.iter().filter(|w| w.open.1) {
            let of = |m: &[u8]| m.first_chunk::<FRAME>().map_or(Frame::Unknown, Frame::decode);
            let there = w.from == me && w.to == to && w.taken.is_none_or(|t| t.0 == its.1);
            let back = w.from == its && w.to == n && w.taken.is_none_or(|t| t.0 == me.1);
            let mut way: Vec<Frame> = w.there.iter().map(|m| of(m)).collect();
            if w.open.0
                && let Some(f) = self.nodes[w.from.0].links.as_ref()
            {
                let u = f.unsent(0);
                way.extend(u[u.len() % FRAME..].chunks(FRAME).map(of));
            }
            for f in way {
                truth += match f {
                    Frame::Data(_, Counted::There) if there => 1,
                    Frame::Data(_, Counted::Here) if back => 1,
                    Frame::End { n, to } if back && to == me.1 => n,
                    _ => 0,
                };
            }
        }
        if other.run == its.1
            && let Some(o) = &other.links
        {
            truth += other.work.iter().filter(|w| w.of == me).count() as u64;
            let e = &o.links[0].members[n % 2];
            truth += if e.incarnation == me.1 { e.owed } else { 0 };
        }
        (count, truth)
    }

    /// What is true at every moment.
    fn holds(&mut self, n: usize) {
        let l = self.nodes[n].links.as_ref().unwrap();
        let c = l.counters;
        assert_eq!((c.end_underflow, c.held_underflow, c.debt_increases, c.sync_r_anomalies), (0, 0, 0, 0));
        let of_live: u64 = l.links[0].members.iter().filter(|e| !e.quarantined).map(|e| e.count).sum();
        assert_eq!(l.live, of_live);
        for m in 0..2 {
            let e = l.links[0].members[m];
            if e.incarnation == 0 {
                continue;
            }
            let (count, truth) = self.truth(n, m);
            assert!(count >= truth, "node {n} counts {count} at member {m}, where {truth} are");
            let was = self.nodes[n].debt[m].filter(|_| e.quarantined);
            assert!(was.is_none_or(|was| e.count <= was), "a debt grew");
        }
        let debt = |e: &Entry| e.quarantined.then_some(e.count);
        let all: Vec<_> = l.links[0].members.iter().map(debt).collect();
        self.nodes[n].debt = [all[0], all[1]];
    }

    fn fault(&mut self) {
        let (n, other) = (self.rng.below(4) as usize, self.rng.below(2) as usize);
        let long = self.now + self.rng.below(if other == 0 { 800 } else { 6000 }) * MS;
        let up = self.nodes[n].links.is_some();
        match self.rng.below(12) {
            0..4 => {
                let some = self.wires.len() as u64;
                if some != 0 {
                    let w = &mut self.wires[self.rng.0 as usize % some as usize];
                    let which = self.rng.below(3);
                    w.frozen = (if which != 0 { long } else { 0 }, if which != 1 { long } else { 0 });
                }
            }
            4 | 5 => {
                // Both ends lose it, with any part of what was on the way.
                let some = self.wires.len() as u64;
                if some != 0 {
                    let at = self.rng.below(some) as usize;
                    let w = &mut self.wires[at];
                    let keep = self.rng.below(w.there.len() as u64 + 1) as usize;
                    w.there.truncate(keep);
                    self.cut(at);
                }
            }
            6 if up => self.nodes[n].paused = long,
            7 if up => self.start(n, false),
            8 if up => self.start(n, true),
            9 if up => {
                let now = self.now;
                let l = self.nodes[n].links.as_mut().unwrap();
                l.block(!l.blocked, now);
            }
            10 => {
                // The other member takes over; this one may not know yet.
                if !up {
                    self.start(n, false);
                }
            }
            11 if self.nodes[n ^ 1].links.is_some() => self.stop(n),
            _ => {}
        }
    }

    fn cut(&mut self, i: usize) {
        let w = &mut self.wires[i];
        if !w.open.0 {
            return;
        }
        let (n, run) = w.from;
        w.open.0 = false;
        let x = &mut self.nodes[n];
        if let Some(l) = x.links.as_mut().filter(|_| x.run == run) {
            l.disconnected(0, self.now);
        }
    }

    fn step(&mut self, ending: bool) {
        self.now += self.rng.below(15) * MS;
        let first = self.rng.below(4) as usize;
        (0..4).for_each(|i| self.turn((first + i) % 4, ending));
        self.wires.retain(|w| w.open.0 || w.open.1);
    }

    fn run(&mut self) {
        for _ in 0..1500 {
            if self.rng.one_in(60) {
                self.fault();
            }
            self.step(false);
        }
        // No more faults, and one primary in each group.
        for g in [0, 2] {
            let keep = if self.nodes[g].links.is_some() { g } else { g + 1 };
            self.stop(keep ^ 1);
            let now = self.now;
            self.nodes[keep].paused = 0;
            self.nodes[keep].links.as_mut().unwrap().block(false, now);
        }
        self.wires.iter_mut().for_each(|w| w.frozen = (0, 0));
        let end = self.now + 12_000 * MS;
        while self.now < end {
            self.step(true);
        }
        for x in self.nodes.iter().filter(|x| x.links.is_some()) {
            let l = x.links.as_ref().unwrap();
            assert!(l.ready(0), "a link stays down");
            let now = l.now();
            // To a member that is gone for good it is owed for good.
            let owed: u64 = l.links[0].members.iter().filter(|e| !e.quarantined).map(|e| e.owed).sum();
            assert_eq!((now.remote_live, now.held_for_peers, owed), (0, 0, 0), "{now:?}");
            assert_eq!(x.open, BTreeSet::new(), "these never ended");
            assert_eq!(x.work.len(), 0);
        }
    }
}

fn runs(seeds: std::ops::Range<u64>, bug: Bug) -> Counters {
    let mut total = Sim::new(0, bug).total;
    for seed in seeds {
        println!("seed {seed}");
        let mut s = Sim::new(seed, bug);
        s.run();
        let all = s.total;
        macro_rules! add { ($($f:ident)*) => { $(total.$f += all.$f;)* } }
        add!(bindings syncs_exact syncs_stale bind_mismatch ends_received replies_returned dispositions stale_tags
             q_in_down q_blocked q_not_bound quarantine_out_resets retirements silence_closes out_resets steers fenced
             m_conflicts);
    }
    total
}

#[test]
fn every_count_is_right_in_any_order() {
    let seeds = std::env::var("SNC_MODEL_RUNS").map_or(1000, |n| n.parse().unwrap());
    let c = runs(1..seeds + 1, Bug::None);
    println!("{c:?}");
    for (name, n) in c.each() {
        let never = ["sync_r_anomalies", "end_underflow", "held_underflow", "debt_increases", "bind_mismatch"];
        let other = ["ignored_frames", "heartbeats_sent", "reply_drops"];
        let uncounted = ["identified", "syncs_sent", "sync_correction", "ends_sent", "end_items_sent"];
        // What a `Purge` names is purged at once here.
        let more = ["end_items_received", "replies_pushed", "quarantines", "stale_tags"];
        let seen = [&never[..], &other, &uncounted, &more].iter().all(|l| !l.contains(&&name["xnode_".len()..]));
        assert!(n != 0 || !seen, "no run came to {name}");
    }
}

#[test]
fn a_broken_link_is_found() {
    for bug in [Bug::SyncFirst, Bug::AnySync, Bug::KeepOld, Bug::NoEnd, Bug::NoResume] {
        let found = std::panic::catch_unwind(|| runs(1..200, bug)).is_err();
        assert!(found, "{bug:?}");
    }
}

#[test]
fn what_a_replaced_run_sent_is_ended_for_nobody() {
    let map = Map::new(parse("a:1:1,b:1:1").unwrap()).unwrap();
    let times = Times { beat: BEAT, dead: DEAD, release: RELEASE };
    let links = |group, incarnation| {
        let mut l = Links::new(&map, Me { group, shard: 0, member: 0, incarnation, accounting: true, times }, None);
        l.listens();
        l
    };
    let now = 5000 * MS;
    let mut b = links(1, 1);
    let mut meet = |run| {
        let mut a = links(0, run);
        a.connected(0, run, now);
        let conn = b.accepted(now + 2 * run * DEAD);
        assert!(b.hello(conn, a.unsent(0), now + 2 * run * DEAD));
        let what = FollowUp { op: 1, fail_op: 0, len: 16, args: [run, 0] };
        let d = Data { source: ObjectId::NULL, target: ObjectId::NULL, what, epoch: 1 };
        let got = b.frame(conn, &Frame::Data(d, Counted::There).encode(), now).unwrap();
        (got.0, b.todo())
    };
    let (old, _) = meet(1);
    let (new, todo) = meet(2);
    assert!(todo.contains(&Do::Purge(old)) && old != new);
    b.dispose(old);
    assert_eq!((b.counters.stale_tags, b.now().end_owed, b.now().held_for_peers), (1, 0, 1));
    assert!(!b.push_reply(
        old,
        Data {
            source: ObjectId::NULL,
            target: ObjectId::NULL,
            what: FollowUp { op: 1, fail_op: 0, len: 16, args: [0; 2] },
            epoch: 1
        },
        now
    ));
    b.dispose(new);
    assert_eq!((b.counters.stale_tags, b.now().end_owed, b.now().held_for_peers), (1, 1, 0));
}
