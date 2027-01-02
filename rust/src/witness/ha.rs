//! One replication group's pair: which node is primary at which term, and whether its standby may be
//! promoted (docs/SYNC_READINESS.md, docs/HEALTH_DECOUPLING.md). Decisions live on the machine "ha/GROUP".

use std::collections::BTreeMap;
use std::sync::{Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use super::net::{self, Endpoint, host_port};
use super::paxos::Value;
use super::serve::Witness;
use super::{Line, say};
use crate::trace::{self, Caller};

pub fn machine(group: u32) -> Vec<u8> {
    format!("ha/{group}").into_bytes()
}

/// Node 0 started as the primary, node 1 as its standby.
pub type Pair = [Endpoint; 2];

pub struct Watching {
    pub pairs: BTreeMap<u32, Pair>,
    pub failover: Duration,
    pub poll: Duration,
    /// Poll liveness with HEALTH, not STATUS only.
    pub health: bool,
}

/// The decision, "UUID TERM DEGRADED PRIMARY". `degraded` is NOT READY: the standby is not proven to hold
/// every acknowledged write, so it is never promoted.
#[derive(Clone, Debug, PartialEq, Eq)]
struct State {
    space: Vec<u8>,
    term: u64,
    degraded: bool,
    primary: usize,
}

impl State {
    /// None for a group whose space is not learned yet.
    fn parse(v: &Value) -> Result<Option<State>, String> {
        if v.body.is_empty() || v.body.starts_with(b"- ") {
            return Ok(None);
        }
        let mut l = Line(&v.body);
        let state = (|| {
            let space = l.word()?.to_vec();
            let term = l.number()?;
            let mut bit = || l.number().filter(|b| *b < 2);
            Some(State { space, term, degraded: bit()? == 1, primary: bit()? as usize })
        })();
        state.map(Some).ok_or_else(|| "bad state".into())
    }

    fn body(&self) -> Vec<u8> {
        [&self.space[..], format!(" {} {} {}", self.term, u8::from(self.degraded), self.primary).as_bytes()].concat()
    }
}

/// `--debug 1` holds: readiness requests before their proposal (DEBUG HOLD), and a promotion between the
/// standby's STATUS and the proposal (DEBUG PROMOTE-GATE).
#[derive(Default)]
pub struct Holds {
    held: Mutex<Held>,
    changed: Condvar,
}

#[derive(Default)]
struct Held {
    requests: bool,
    promotions: bool,
    now: u32,
    total: u32,
}

impl Holds {
    fn lock(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap()
    }

    fn request(&self) {
        let mut h = self.lock();
        if h.requests {
            h.now += 1;
            h.total += 1;
            h = self.changed.wait_while(h, |h| h.requests).unwrap();
            h.now -= 1;
        }
    }

    pub fn hold(&self) {
        let mut h = self.lock();
        h.requests = true;
        h.total = 0;
    }

    pub fn release(&self) -> u32 {
        let mut h = self.lock();
        h.requests = false;
        self.changed.notify_all();
        h.now
    }

    pub fn counts(&self) -> (u32, u32) {
        let h = self.lock();
        (h.now, h.total)
    }

    pub fn gate(&self, on: bool) {
        self.lock().promotions = on;
        self.changed.notify_all();
    }
}

/// The fields a node reports, from "role=R key=value ...". An answer that does not start with a role is no
/// answer to the question, and a field given twice is none.
struct Report(Vec<u8>);

impl Report {
    fn get(&self, key: &str) -> Option<&[u8]> {
        if !self.0.starts_with(b"role=") {
            return None;
        }
        let mut found =
            self.0.split(u8::is_ascii_whitespace).filter_map(|f| f.strip_prefix(key.as_bytes())?.strip_prefix(b"="));
        found.next().filter(|_| found.next().is_none())
    }

    fn term(&self) -> Option<u64> {
        Line(self.get("term")?).number()
    }

    fn serves_as_primary(&self) -> bool {
        matches!(self.get("role"), Some(b"p" | b"n"))
    }
}

/// Asks one node of a pair. A node that does not know HEALTH is polled with STATUS, and HEALTH is tried
/// again every 10 s, so an upgraded node is picked up without a restart.
struct Poller<'a> {
    w: &'a Witness,
    group: u32,
    node: usize,
    at: &'a Endpoint,
    status_until: Option<Instant>,
}

impl Poller<'_> {
    fn ask(&self, verb: &str) -> Option<Report> {
        let asked = Instant::now();
        let r = net::ask(self.at.addr, verb.as_bytes(), self.w.watching.poll).ok();
        let ms = asked.elapsed().as_secs_f64() * 1e3;
        if r.is_none() || ms >= 20.0 {
            let reply = r.as_deref().unwrap_or_default();
            let reply = String::from_utf8_lossy(&reply[..reply.len().min(60)]);
            trace::emit(format_args!(
                "witness_ask group={} node={} port={} verb={verb} ok={} ms={ms:.1} reply={reply}",
                self.group,
                self.node,
                self.at.addr.port(),
                u8::from(r.is_some())
            ));
        }
        r.map(Report)
    }

    /// None is silence.
    fn liveness(&mut self) -> Option<Report> {
        let now = Instant::now();
        if !self.w.watching.health || self.status_until.is_some_and(|until| now < until) {
            return self.ask("STATUS");
        }
        let r = self.ask("HEALTH")?;
        let known = r.get("role").is_some_and(|role| !role.is_empty());
        if known == self.status_until.is_some() {
            let what = if known {
                "answers HEALTH: polled with HEALTH again"
            } else {
                "does not know HEALTH: polled with STATUS (a busy shard there still reads as silence)"
            };
            self.w.log(format_args!("group {} node {} {what}", self.group, self.node));
        }
        if known {
            self.status_until = None;
            return Some(r);
        }
        self.status_until = Some(now + Duration::from_secs(10));
        self.ask("STATUS")
    }
}

impl Witness {
    fn log(&self, what: std::fmt::Arguments) {
        say(format_args!("t={:.2} {what}", self.start.elapsed().as_secs_f64()));
    }

    fn known(&self, group: u32) -> Option<State> {
        State::parse(&self.paxos.chosen(&machine(group))).ok()?
    }

    pub fn describe(&self, group: u32) -> String {
        let v = self.paxos.chosen(&machine(group));
        let (term, primary, alone) =
            State::parse(&v).ok().flatten().map_or((0, 0, false), |s| (s.term, s.primary, s.degraded));
        let alone = if alone { ", running without its standby" } else { "" };
        format!("group {group}: state version {}, term {term}, primary node {primary}{alone}", v.version)
    }

    /// DEGRADE|NOTREADY SPACE TERM [GROUP] after=N  the primary may run without its standby
    /// READY SPACE TERM [GROUP] after=N             its standby holds every acknowledged write
    ///
    /// Every NOT READY takes a fresh version, and READY names the one its proof follows, so a READY
    /// delayed past a later NOT READY is refused (docs/SYNC_READINESS.md 7). SYNCED names none and is refused.
    pub fn readiness(&self, verb: &[u8], mut l: Line) -> Vec<u8> {
        let not_ready = matches!(verb, b"DEGRADE" | b"NOTREADY");
        let (mut term, mut group, mut after) = (0, None, None);
        let space = (|| {
            let space = l.word()?;
            term = l.number()?;
            while let Some(w) = l.word() {
                match w.strip_prefix(b"after=") {
                    Some(n) if after.is_none() => after = Some(Line(n).number()?),
                    None if group.is_none() => {
                        group = Some(u32::try_from(Line(w).number()?).ok().filter(|g| *g < 1 << 31)?);
                    }
                    _ => return None,
                }
            }
            (after.is_some() || verb == b"SYNCED").then_some(space)
        })();
        let of_space = || {
            let holds = |g: &&u32| self.known(**g).is_some_and(|s| Some(&s.space[..]) == space);
            self.watching.pairs.keys().rfind(holds).copied().unwrap_or(0)
        };
        let group = group.unwrap_or_else(of_space);
        let after = after.unwrap_or(0);
        let r = match space {
            None => Err("bad request".to_string()),
            Some(_) if !self.watching.pairs.contains_key(&group) => Err(not_watched(group)),
            Some(space) => {
                if !not_ready {
                    self.holds.request();
                }
                self.decide_readiness(verb, group, space, term, after, not_ready)
            }
        };
        let reply = match r {
            Ok(_) if verb == b"DEGRADE" => "OK".to_string(),
            Ok(version) => format!("OK v={version}"),
            Err(why) => format!("NO {why}"),
        };
        let what = match verb {
            b"DEGRADE" => "continues without its standby".to_string(),
            b"NOTREADY" => "NOT READY".into(),
            b"READY" => format!("READY after={after}"),
            _ => "SYNCED (no causal base)".into(),
        };
        let verb = String::from_utf8_lossy(verb);
        self.log(format_args!("group {group} {verb}: primary term {term} {what}: {reply}"));
        reply.into_bytes()
    }

    fn decide_readiness(
        &self,
        verb: &[u8],
        group: u32,
        space: &[u8],
        term: u64,
        after: u64,
        not_ready: bool,
    ) -> Result<u64, String> {
        // A NOT READY chosen but announced to nobody must be finished first: on the older READY this one
        // would find nothing to change and answer OK while NOT READY is chosen.
        if verb == b"READY" {
            self.paxos.read_linear(&machine(group), false).ok_or("no quorum")?;
        }
        let change = |base: &Value| {
            let v = base.version;
            // Learning records which node is primary, so nothing comes before it.
            let s = State::parse(base)?.ok_or("not learned yet")?;
            if space != s.space {
                Err("another space".into())
            } else if term != s.term {
                Err(format!("term {term} was replaced by {}", s.term))
            } else if verb == b"SYNCED" {
                Err("SYNCED has no causal base: READY uuid term [group] after=N is required".into())
            } else if not_ready && !s.degraded && v > after {
                Err(format!("ready since v={v}"))
            } else if !not_ready && v < after {
                Err(format!("behind v={v}"))
            } else if !not_ready && s.degraded && v != after {
                Err(format!("not ready since v={v}"))
            } else {
                Ok(State { degraded: not_ready, ..s }.body())
            }
        };
        self.paxos.propose(&machine(group), change, not_ready)
    }

    /// SLOT SPACE HOST:PORT [GROUP]: a linear read that names the asking node's place in its pair, the node
    /// this witness polls at HOST:PORT.
    ///   -> SLOT VERSION SPACE|- TERM PRIMARY DEGRADED PLACE NODE0 NODE1
    pub fn slot(&self, mut l: Line) -> Result<Vec<u8>, String> {
        let (space, at) = l.word().zip(l.word()).ok_or("bad request")?;
        let (host, port) = str::from_utf8(at).ok().and_then(host_port).ok_or("bad request")?;
        let at = format!("{host}:{port}");
        let pairs = &self.watching.pairs;
        let group = match l.word() {
            Some(g) => Line(g).number().and_then(|g| u32::try_from(g).ok()).ok_or("bad request")?,
            // A lone pair: the group of its space, else the one unlearned group that polls this endpoint.
            None => pairs.keys().rfind(|g| self.known(**g).is_some_and(|s| s.space == space)).copied().unwrap_or_else(
                || {
                    let polls = |(g, p): &(&u32, &Pair)| self.known(**g).is_none() && p.iter().any(|n| n.name == at);
                    let mut fresh = pairs.iter().filter(polls);
                    fresh.next().filter(|_| fresh.next().is_none()).map_or(0, |(g, _)| *g)
                },
            ),
        };
        let pair = pairs.get(&group).ok_or_else(|| not_watched(group))?;
        let place = match pair.each_ref().map(|n| n.name == at) {
            [true, false] => 0,
            [false, true] => 1,
            _ => return Err("ambiguous identity".into()),
        };
        let v = self.paxos.read_linear(&machine(group), false).ok_or("no quorum")?;
        let s = match State::parse(&v)? {
            Some(s) if s.space != space => return Err("another space".into()),
            Some(s) => s,
            None => State { space: b"-".to_vec(), term: 0, degraded: false, primary: 0 },
        };
        let head = format!("SLOT {} ", v.version);
        let tail =
            format!(" {} {} {} {place} {} {}", s.term, s.primary, u8::from(s.degraded), pair[0].name, pair[1].name);
        Ok([head.as_bytes(), &s.space, tail.as_bytes()].concat())
    }

    /// Watches one group: learns its primary, and promotes the standby once the primary has been silent
    /// for the failover time, only from READY.
    pub fn watch(&self, group: u32, pair: &Pair) -> ! {
        let _caller = Caller::enter("watch");
        let mut nodes = [0, 1].map(|node| Poller { w: self, group, node, at: &pair[node], status_until: None });
        let poll = self.watching.poll;
        let mut heard = self.start;
        let mut watched = 0;
        // The last term reported in the log, and the promotion this witness's own proposal made.
        let mut announced = None;
        let mut decided: Option<(u64, Instant, Duration)> = None;
        let mut refused = None;
        let mut last_promote: Option<Instant> = None;
        let mut reported_up = false;
        let (mut looked, mut late) = (self.start, false);
        let mut pause = Duration::ZERO;
        loop {
            thread::sleep(std::mem::replace(&mut pause, poll));
            let v = self.paxos.chosen(&machine(group));
            let known = State::parse(&v);
            let Ok(Some(st)) = known else {
                if known == Ok(None) {
                    reported_up |= self.learn(group, &mut nodes);
                }
                continue;
            };
            if v.version != watched {
                // The primary a new decision names gets a full timeout from now.
                watched = v.version;
                (heard, looked) = (Instant::now(), Instant::now());
            }
            let (mut serves, mut promoting) = (false, false);
            if let Some(r) = nodes[st.primary].liveness() {
                let term = r.term();
                if r.serves_as_primary() && term == Some(st.term) {
                    let now = Instant::now();
                    (heard, serves) = (now, true);
                    if announced != Some(st.term) {
                        let (t, p) = (st.term, st.primary);
                        match decided {
                            Some((term, at, silent)) if term == t => self.log(format_args!(
                                "group {group} failover: primary silent for {:.2}s, standby promoted to term {t} in \
                                 {:.3}s",
                                silent.as_secs_f64(),
                                (now - at).as_secs_f64()
                            )),
                            _ if announced.is_some() => self.log(format_args!(
                                "group {group} failover learned: node {p} serves as primary, term {t}"
                            )),
                            _ if !reported_up => {
                                self.log(format_args!("group {group} primary up: term {t} (learned from a peer)"));
                            }
                            _ => {}
                        }
                        reported_up = true;
                        announced = Some(t);
                    }
                } else if r.get("role") == Some(b"s")
                    && term.and_then(|t| t.checked_add(1)) == Some(st.term)
                    && r.get("uuid") == Some(&st.space)
                {
                    // A decided promotion is never undone: a lost reply may hide one that happened.
                    promoting = true;
                    if last_promote.is_none_or(|at| at.elapsed() >= Duration::from_millis(50)) {
                        let ask = [format!("PROMOTE {} ", st.term).as_bytes(), &st.space].concat();
                        if let Ok(r) = net::ask(pair[st.primary].addr, &ask, Duration::from_secs(1))
                            && r.starts_with(b"NO")
                            && refused != Some(st.term)
                        {
                            refused = Some(st.term);
                            self.log(format_args!(
                                "group {group} decided promotion refused by node {} at term {}: {}",
                                st.primary,
                                st.term,
                                String::from_utf8_lossy(&r)
                            ));
                        }
                        last_promote = Some(Instant::now());
                    }
                }
            }
            let round = looked.elapsed();
            looked += round;
            if promoting {
                pause = Duration::from_millis(2);
            }
            if promoting || serves {
                late = false;
                continue;
            }
            // A sleep and a question take two polls. A longer round had a pause of this process in it: it shows one
            // question without an answer, and the primary is asked once more first. Where every round is as long, they
            // count all the same.
            let first_late = !std::mem::replace(&mut late, 2 * round > 5 * poll) && late;
            if late {
                heard += round - poll;
            }
            if first_late || heard.elapsed() < self.watching.failover {
                continue;
            }
            trace::emit(format_args!(
                "witness_suspect group={group} primary={} term={} silent_ms={:.1} degraded={}",
                st.primary,
                st.term,
                heard.elapsed().as_secs_f64() * 1e3,
                u8::from(st.degraded)
            ));
            if st.degraded {
                continue;
            }
            let at = Instant::now();
            if self.promote(group, v.version, &st, &nodes[1 - st.primary]) {
                decided = Some((st.term + 1, at, at - heard));
            }
        }
    }

    /// Records whichever node serves as primary, NOT READY until it proves its standby. True when this
    /// witness's proposal said so.
    fn learn(&self, group: u32, nodes: &mut [Poller; 2]) -> bool {
        let serving = nodes.iter_mut().find_map(|n| {
            let r = n.liveness().filter(Report::serves_as_primary)?;
            let space = r.get("uuid").filter(|u| !u.is_empty() && *u != b"-")?.to_vec();
            Some(State { space, term: r.term()?, degraded: true, primary: n.node })
        });
        let Some(s) = serving else { return false };
        let change = |base: &Value| Ok(State::parse(base)?.unwrap_or_else(|| s.clone()).body());
        let ok = self.paxos.propose(&machine(group), change, false).is_ok();
        if ok {
            self.log(format_args!("group {group} primary up: term {}", s.term));
        }
        ok
    }

    /// Proposes the standby as the next term's primary if it may be; true when this proposal decided it.
    fn promote(&self, group: u32, version: u64, st: &State, standby: &Poller) -> bool {
        // STATUS, never HEALTH: it needs every shard of the standby to run a task in time, and a standby
        // with a stuck shard must not be promoted.
        let Some(r) = standby.ask("STATUS") else { return false };
        if r.get("role") != Some(b"s") || r.get("proven") != Some(b"1") {
            return false;
        }
        if self.debug && self.holds.lock().promotions {
            self.log(format_args!("group {group} promotion gated after the standby's STATUS"));
            drop(self.holds.changed.wait_while(self.holds.lock(), |h| h.promotions).unwrap());
        }
        let mut ours = false;
        let change = |base: &Value| {
            ours = false;
            if base.version != version {
                return Ok(base.body.clone());
            }
            if r.get("uuid") != Some(&st.space) || r.term() != Some(st.term) {
                return Err("the standby is not the primary's".into());
            }
            let term = st.term.checked_add(1).filter(|t| *t < u64::MAX).ok_or("no term is left after this one")?;
            ours = true;
            Ok(State { space: st.space.clone(), term, degraded: true, primary: standby.node }.body())
        };
        let proposed = Instant::now();
        let r = self.paxos.propose(&machine(group), change, false);
        trace::emit(format_args!(
            "witness_propose_promote group={group} to={} term={} result={:.40} ours={} propose_ms={:.1}",
            standby.node,
            st.term.wrapping_add(1),
            r.as_ref().map_or_else(|why| format!("NO {why}"), |_| "OK".into()),
            u8::from(ours),
            proposed.elapsed().as_secs_f64() * 1e3
        ));
        r.is_ok() && ours
    }
}

fn not_watched(group: u32) -> String {
    format!("group {group} is not watched here")
}
