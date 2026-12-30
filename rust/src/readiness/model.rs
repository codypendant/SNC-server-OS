//! `Talk` with a small model of the rest, in every order (docs/RUST_STAGE4_DESIGN.md 5): the witnesses' record, a pair
//! of two shards, requests and answers that are late, lost or run twice, nodes that stop, and a standby that comes back
//! with less. Only the order of versions and of positions matters, so the states are finite, and all are visited.

use std::collections::{HashMap, VecDeque};
use std::hash::{DefaultHasher, Hash, Hasher};

use super::*;

const SHARDS: usize = 2;
/// Records that a standby may lack.
const BEHIND: u64 = 1;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct Part {
    /// How far the primary's disk is, and what a client has an OK for.
    here: u64,
    acked: u64,
    /// The highest that the standby acknowledged to this process of the primary.
    known: u64,
    there: u64,
    /// The link, with what the standby has shown on it.
    link: Option<u64>,
    late: bool,
    regressed: bool,
    /// The standby's proof, from this process of it and of the term it has.
    proven: bool,
}

/// A primary's process.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
struct Node {
    talk: Talk,
    named: bool,
    alone: bool,
    /// The standby's word still lasts.
    lease: bool,
    asked: Option<Ask>,
    answer: Option<Heard>,
    replaced: bool,
}

impl Node {
    fn serves(&self) -> bool {
        self.named && !self.replaced && (self.alone || self.lease)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Flight {
    ask: Ask,
    awaited: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
struct World {
    version: u64,
    ready: bool,
    /// The witnesses have chosen the standby, and it does not know yet.
    chosen: bool,
    primary: Node,
    seed_wanted: bool,
    flights: Vec<Flight>,
    part: [Part; SHARDS],
    /// The standby has no data of its own.
    empty: bool,
    /// READY was asked for while the standby lacked an acknowledged write.
    early: bool,
    /// The primary that was replaced. Its node is the standby once this process is gone.
    old: Option<Node>,
}

/// How much may happen.
#[derive(Clone, Copy)]
struct Limits {
    /// Requests under way, those that nobody waits for any more too.
    flights: usize,
    /// The standby may come back with less than it had.
    less: bool,
}

/// A build with one rule left out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Broken {
    No,
    /// READY is taken whatever it names.
    After,
    /// READY from a proof read before the NOT READY it names.
    OldProof,
    /// The standby's proof outlives its process.
    KeptProof,
    OneShard,
    /// The standby takes over while its word to the primary lasts.
    Lease,
    /// The primary still serves alone once it has asked for READY.
    Alone,
    /// NOT READY is answered with a version that was answered before.
    SameVersion,
    /// READY names a NOT READY from before one whose answer was lost.
    KeptBase,
}

struct Next {
    what: &'static str,
    fault: bool,
    to: World,
}

impl World {
    fn seen(&self) -> Seen {
        let p = &self.part;
        Seen {
            healthy: p.iter().all(|p| p.link.is_some() && !p.late),
            ready: p.iter().all(|p| !p.late && p.link.is_some_and(|shown| shown >= p.here)),
            blocked: p.iter().any(|p| p.late),
            regressed: p.iter().any(|p| p.regressed),
            seed: self.seed_wanted,
        }
    }

    fn unlink(&mut self) {
        self.part.iter_mut().for_each(|p| p.link = None);
    }

    /// The witnesses' side of a request (docs/SYNC_READINESS.md 7.2), chosen or refused in one step.
    fn decide(&mut self, ask: Ask, broken: Broken) -> Heard {
        if self.chosen {
            return Heard::Replaced;
        }
        match ask {
            Ask::NotReady { after, .. } if self.ready && self.version > after => Heard::ReadySince(self.version),
            Ask::NotReady { .. } => {
                if self.ready || broken != Broken::SameVersion {
                    self.version += 1;
                }
                self.ready = false;
                Heard::Ok(self.version)
            }
            Ask::Ready { .. } if self.ready => Heard::Ok(self.version),
            Ask::Ready { after } if after != self.version && broken != Broken::After => Heard::NotReadySince,
            Ask::Ready { .. } => {
                (self.version, self.ready) = (self.version + 1, true);
                Heard::Ok(self.version)
            }
        }
    }

    /// What the primary's thread does with an answer.
    fn hear(n: &mut Node, ask: Ask, mut heard: Heard, names: bool, seed_wanted: &mut bool) {
        if let (Ask::NotReady { .. }, Heard::Ok(v)) = (ask, heard)
            && !n.named
            && !names
        {
            heard = Heard::Unnamed(v);
        }
        match n.talk.heard(ask, heard) {
            Did::NotReady(_) => (n.named, n.alone, *seed_wanted) = (true, true, false),
            Did::Withdraw => (n.named, n.alone, n.replaced) = (false, false, true),
            _ => {}
        }
    }

    fn may_lead(&self, broken: Broken) -> bool {
        let shards = if broken == Broken::OneShard { 1 } else { SHARDS };
        !self.empty && self.part[..shards].iter().all(|p| p.proven)
    }

    fn next(&self, can: Limits, broken: Broken) -> Vec<Next> {
        let mut all = Vec::new();
        let mut add = |what, fault, f: &dyn Fn(&mut World)| {
            let mut to = self.clone();
            f(&mut to);
            to.tidy();
            if to != *self {
                all.push(Next { what, fault, to });
            }
        };
        let n = &self.primary;
        let standby = !self.empty && self.old.is_none();

        for s in 0..SHARDS {
            let p = &self.part[s];
            let floor = p.there.min(p.acked);
            if n.serves() && p.here < floor + BEHIND {
                add("write", true, &|w| w.part[s].here += 1);
            }
            if standby && !n.replaced && p.link.is_none() {
                add("link", false, &|w| {
                    let p = &mut w.part[s];
                    p.regressed |= p.there < p.known;
                    p.known = p.known.max(p.there);
                    p.acked = p.acked.max(p.known);
                    (p.link, p.late) = (Some(p.there), false);
                });
                add("away for too long", true, &|w| w.part[s].late = true);
            }
            if let Some(shown) = p.link {
                add("receive", false, &|w| w.part[s].there = w.part[s].here);
                add("acknowledge", false, &|w| {
                    let p = &mut w.part[s];
                    p.link = Some(p.there);
                    p.known = p.known.max(p.there);
                    p.acked = p.acked.max(p.known);
                });
                if shown >= p.here {
                    add("prove", false, &|w| (w.part[s].proven, w.part[s].regressed) = (true, false));
                }
                add("cut", true, &|w| w.part[s].link = None);
            }
            if can.less && standby && p.acked < p.there + BEHIND {
                add("the standby comes back with less", true, &|w| {
                    w.unlink();
                    w.part[s].there -= 1;
                    if broken != Broken::KeptProof {
                        w.part.iter_mut().for_each(|p| p.proven = false);
                    }
                });
            }
        }

        if standby {
            if self.part.iter().any(|p| p.link.is_some()) && !n.replaced {
                add("lease", false, &|w| w.primary.lease = true);
            }
            add("the standby starts again", true, &|w| {
                w.unlink();
                if broken != Broken::KeptProof {
                    w.part.iter_mut().for_each(|p| p.proven = false);
                }
            });
            add("the standby loses its disk", true, &|w| {
                w.unlink();
                w.empty = true;
                w.part.iter_mut().for_each(|p| p.proven = false);
            });
        }
        add("the lease ends", false, &|w| w.primary.lease = false);
        if self.empty && self.old.is_none() && !n.replaced {
            add("ask for a seed", false, &|w| {
                if !w.primary.alone {
                    w.seed_wanted = true;
                    return;
                }
                w.empty = false;
                w.part.iter_mut().for_each(|p| p.there = p.acked - 1);
            });
        }

        if !n.replaced && n.asked.is_none() && self.flights.len() < can.flights {
            add("ask", false, &|w| {
                let mut seen = w.seen();
                if broken == Broken::OldProof {
                    seen.ready |= seen.healthy;
                }
                let base = w.primary.talk.base;
                let Some(ask) = w.primary.talk.next(seen) else { return };
                if broken == Broken::KeptBase {
                    w.primary.talk.base = base;
                }
                w.early = matches!(ask, Ask::Ready { .. }) && w.part.iter().any(|p| p.there < p.acked);
                if matches!(ask, Ask::Ready { .. }) && broken != Broken::Alone {
                    w.primary.alone = false;
                }
                w.primary.asked = Some(ask);
                w.flights.push(Flight { ask, awaited: true });
            });
        }
        for (i, f) in self.flights.iter().enumerate() {
            let (f, awaited) = (*f, f.awaited && n.answer.is_none());
            add("answer", false, &|w| {
                w.flights.remove(i);
                let heard = w.decide(f.ask, broken);
                if awaited {
                    w.primary.answer = Some(heard);
                }
            });
            // The next witness is asked the same while the first is still at it.
            add("answer, and run it again later", true, &|w| {
                let heard = w.decide(f.ask, broken);
                w.flights[i].awaited = false;
                if awaited {
                    w.primary.answer = Some(heard);
                }
            });
            add("lose the request", false, &|w| {
                w.flights.remove(i);
            });
            if awaited {
                add("lose the answer", true, &|w| {
                    w.flights.remove(i);
                    w.decide(f.ask, broken);
                });
            }
        }
        if let Some(ask) = n.asked {
            add("hear", false, &|w| {
                let heard = w.primary.answer.take().unwrap_or(Heard::Nothing);
                w.primary.asked = None;
                w.flights.iter_mut().for_each(|f| f.awaited = false);
                let names = !w.chosen;
                World::hear(&mut w.primary, ask, heard, names, &mut w.seed_wanted);
            });
        }
        if !self.chosen {
            add("the primary starts again", true, &|w| {
                w.primary = Node::default();
                w.seed_wanted = false;
                w.flights.iter_mut().for_each(|f| f.awaited = false);
                w.part.iter_mut().for_each(|p| (p.known, p.link, p.late, p.regressed) = (0, None, false, false));
            });
        }

        if self.ready && !self.chosen && standby && self.may_lead(broken) {
            add("choose the standby", true, &|w| {
                (w.version, w.ready, w.chosen) = (w.version + 1, false, true);
            });
        }
        if self.chosen && self.may_lead(broken) && (!n.lease || broken == Broken::Lease) {
            add("the standby takes over", false, &|w| {
                let mut talk = Talk::default();
                talk.promoted();
                let leads = Node { talk, named: true, alone: true, ..Node::default() };
                let was = std::mem::replace(&mut w.primary, leads);
                w.old = Some(was);
                // Nothing that is still under way is of this term.
                w.flights.clear();
                (w.chosen, w.seed_wanted, w.empty) = (false, false, true);
                for p in &mut w.part {
                    *p = Part { here: p.there, there: p.there, acked: p.acked, ..Part::default() };
                }
            });
        }
        if let Some(old) = &self.old {
            add("the old primary ends", false, &|w| w.old = None);
            add("the old primary's lease ends", false, &|w| w.old.as_mut().unwrap().lease = false);
            if let (Some(ask), Some(heard)) = (old.asked, old.answer) {
                add("the old primary hears", false, &|w| {
                    let old = w.old.as_mut().unwrap();
                    (old.asked, old.answer) = (None, None);
                    World::hear(old, ask, heard, false, &mut false);
                });
            }
        }
        all
    }

    /// Versions and positions become their ranks, so that two states that differ in nothing else are one.
    fn tidy(&mut self) {
        let mut all = vec![0];
        self.versions(&mut |v| all.push(*v));
        all.sort_unstable();
        all.dedup();
        self.versions(&mut |v| *v = all.binary_search(v).unwrap() as u64);
        for p in &mut self.part {
            let floor = p.there.min(p.acked);
            p.known = p.known.max(floor);
            for v in [&mut p.here, &mut p.acked, &mut p.known, &mut p.there].into_iter().chain(&mut p.link) {
                *v = *v + 1 - floor;
            }
        }
        self.part.sort_unstable();
        self.flights.sort_by_key(|f| (f.awaited, format!("{:?}", f.ask)));
    }

    fn versions(&mut self, f: &mut impl FnMut(&mut u64)) {
        f(&mut self.version);
        for n in [&mut self.primary].into_iter().chain(&mut self.old) {
            let t = &mut n.talk;
            [&mut t.base, &mut t.newest, &mut t.known].into_iter().for_each(&mut *f);
            if let Some(Ask::NotReady { after, .. } | Ask::Ready { after }) = &mut n.asked {
                f(after);
            }
            if let Some(Heard::Ok(v) | Heard::ReadySince(v) | Heard::Unnamed(v)) = &mut n.answer {
                f(v);
            }
        }
        for flight in &mut self.flights {
            let (Ask::NotReady { after, .. } | Ask::Ready { after }) = &mut flight.ask;
            f(after);
        }
    }

    fn wrong(&self) -> Option<&'static str> {
        if self.old.as_ref().is_some_and(Node::serves) && self.primary.serves() {
            return Some("two nodes serve");
        }
        if self.early {
            return Some("READY too early");
        }
        if self.part.iter().any(|p| p.acked > p.here) {
            return Some("a write that a client has an OK for is gone");
        }
        None
    }

    /// Ready, with nothing under way.
    fn good(&self) -> bool {
        self.ready && !self.chosen && self.primary.serves() && self.may_lead(Broken::No)
    }

    /// Chosen, and it no longer has the proof: that waits for an operator.
    fn stuck(&self) -> bool {
        self.chosen && !self.may_lead(Broken::No)
    }
}

/// Whole states would not fit into memory.
fn name(w: &World) -> (u64, u64) {
    let hash = |seed: u64| {
        let mut h = DefaultHasher::new();
        (seed, w).hash(&mut h);
        h.finish()
    };
    (hash(0), hash(1))
}

/// Visits every state. What is wrong in one, with the way there.
fn explore(can: Limits, broken: Broken) -> Result<usize, String> {
    let mut first = World { version: 1, empty: true, ..World::default() };
    first.tidy();
    let mut index = HashMap::from([(name(&first), 0)]);
    let mut from: Vec<(usize, &str)> = vec![(0, "start")];
    let (mut back, mut good, mut stuck) = (vec![Vec::new()], vec![false], vec![false]);
    let mut queue = VecDeque::from([first]);
    let mut at = 0;
    let way = |from: &[(usize, &str)], mut i: usize| {
        let mut steps = Vec::new();
        while i != 0 {
            steps.push(from[i].1);
            i = from[i].0;
        }
        steps.reverse();
        steps.join("\n  ")
    };
    while let Some(w) = queue.pop_front() {
        for n in w.next(can, broken) {
            let i = match index.get(&name(&n.to)) {
                Some(&i) => i,
                None => {
                    let i = from.len();
                    from.push((at, n.what));
                    if let Some(wrong) = n.to.wrong() {
                        return Err(format!("{wrong}:\n  {}\n{:#?}", way(&from, i), n.to));
                    }
                    back.push(Vec::new());
                    good.push(n.to.good());
                    stuck.push(n.to.stuck());
                    index.insert(name(&n.to), i);
                    queue.push_back(n.to);
                    i
                }
            };
            if !n.fault {
                back[i].push(at);
            }
        }
        at += 1;
    }
    // Without a fault, each leads to READY again.
    let mut reach = good.clone();
    let mut todo: Vec<usize> = (0..good.len()).filter(|&i| good[i]).collect();
    while let Some(i) = todo.pop() {
        for &j in &back[i] {
            if !std::mem::replace(&mut reach[j], true) {
                todo.push(j);
            }
        }
    }
    match (0..reach.len()).find(|&i| !reach[i] && !stuck[i]) {
        Some(i) => Err(format!("never READY again:\n  {}", way(&from, i))),
        None => Ok(reach.len()),
    }
}

/// Both at once are 11 million states: SNC_ALL_ORDERS=1.
const SMALL: [Limits; 2] = [Limits { flights: 2, less: false }, Limits { flights: 1, less: true }];

#[test]
fn in_every_order() {
    let all = [Limits { flights: 2, less: true }];
    let which = if std::env::var_os("SNC_ALL_ORDERS").is_some() { &all[..] } else { &SMALL };
    for &can in which {
        let states = explore(can, Broken::No).unwrap_or_else(|e| panic!("{e}"));
        assert!(states > 100_000, "{states}");
    }
}

/// A proof of an older term is not here: with two nodes, the standby of a new term is a new process.
#[test]
fn each_rule_is_needed() {
    use Broken::*;
    const LOST: &str = "a write that a client has an OK for is gone";
    let [late, less] = SMALL;
    for (broken, can, wrong) in [
        (After, late, "two nodes serve"),
        (OldProof, less, "READY too early"),
        (KeptProof, less, LOST),
        (OneShard, less, LOST),
        (Lease, late, "two nodes serve"),
        (Alone, late, "two nodes serve"),
        (SameVersion, late, "two nodes serve"),
        (KeptBase, late, "never READY again"),
    ] {
        match explore(can, broken) {
            Ok(_) => panic!("{broken:?}: nothing wrong"),
            Err(e) => assert!(e.starts_with(wrong), "{broken:?}: {e}"),
        }
    }
}
