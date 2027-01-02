//! The thread that tells the witnesses how this primary and its standby are, and does what they answer.

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use snc_core::lease::ask;
use snc_core::trace::{self, Caller};
use snc_core::{Ask, Did, Heard, Progress, Seen, Talk, Team, Why};

use crate::control::Desks;
use crate::say;

/// A witness first agrees with the others, then answers.
pub const PATIENCE: Duration = Duration::from_millis(1500);
const EVERY: Duration = Duration::from_millis(50);

/// The witnesses of this node's group.
#[derive(Clone)]
pub struct Witnesses {
    pub all: Vec<SocketAddr>,
    pub space: String,
    /// Where they dial this node's admin port, which is how they know it.
    pub endpoint: String,
    pub old: bool,
    /// " 3": they keep a record for each group of a cluster.
    pub group: String,
}

/// What they have on record of the group.
pub struct Named {
    pub version: u64,
    /// `-`: of no group yet.
    pub space: String,
    pub term: u64,
    /// The primary is this node.
    pub here: bool,
    nodes: String,
}

impl Witnesses {
    /// The first answer. One that does not know the request is of an older build: the next one may know it.
    fn first(&mut self, request: &str) -> Option<String> {
        let _caller = Caller::enter("ask_witness");
        for w in &self.all {
            let since = Instant::now();
            let said = ask(w, request, PATIENCE);
            trace::emit(format_args!(
                "ask_witness port={} req={request:.24} ok={} ms={:.1} reply={:.40}",
                w.port(),
                u8::from(said.is_ok()),
                since.elapsed().as_secs_f64() * 1e3,
                said.as_deref().unwrap_or_default()
            ));
            match said {
                Ok(r) if r.starts_with("NO unknown request") => {
                    if !std::mem::replace(&mut self.old, true) {
                        let verb = request.split(' ').next().unwrap_or_default();
                        say(format_args!(
                            "witness {w} does not know {verb} (an older binary): asking the next one; this group's \
                             readiness is not protected until every witness is upgraded"
                        ));
                    }
                }
                Ok(r) => return Some(r.trim_end().into()),
                Err(_) => {}
            }
        }
        None
    }

    pub fn slot(&self) -> String {
        format!("SLOT {} {}{}\n", self.space, self.endpoint, self.group)
    }

    /// What most of them have on record, or why that is not known.
    pub fn record(&self, patience: Duration) -> Result<Named, String> {
        let mut answers: Vec<Named> = Vec::new();
        for w in &self.all {
            let Ok(r) = ask(w, &self.slot(), patience) else { continue };
            if r.trim_end() == "NO ambiguous identity" {
                return Err(format!(
                    "ambiguous identity: witness {w} dials neither or both of its nodes at this node's admin endpoint \
                     (--admin-endpoint)"
                ));
            }
            let Some(n) = named(&r) else { continue };
            if answers.first().is_some_and(|a| a.nodes != n.nodes) {
                return Err("the witnesses disagree on this group's node endpoints".into());
            }
            answers.push(n);
        }
        if answers.len() <= self.all.len() / 2 {
            return Err("no witness majority answered".into());
        }
        Ok(answers.into_iter().rev().max_by_key(|n| n.version).expect("most of them"))
    }

    fn name(&self, term: u64) -> Result<(), String> {
        let n = self.record(PATIENCE)?;
        let here = n.here && n.space == self.space && n.term == term;
        here.then_some(()).ok_or("the record names another primary".into())
    }
}

/// SLOT VERSION SPACE TERM PRIMARY DEGRADED SLOT ENDPOINT ENDPOINT
fn named(line: &str) -> Option<Named> {
    let w: Vec<&str> = line.split_ascii_whitespace().collect();
    let ["SLOT", version, space, term, primary, _, slot, a, b, ..] = w[..] else { return None };
    let (version, term) = (version.parse().ok()?, term.parse().ok()?);
    Some(Named { version, space: space.into(), term, here: primary == slot, nodes: format!("{slot} {a} {b}") })
}

pub struct Duty {
    pub who: Witnesses,
    pub desks: Desks,
    pub progress: Arc<Progress>,
    talk: Talk,
    /// The term that `talk` is about; `u64::MAX`: none yet.
    term: u64,
    /// The term that this process started with.
    first: u64,
    refused: bool,
    unnamed: bool,
}

impl Duty {
    pub fn new(who: Witnesses, desks: Desks, progress: Arc<Progress>, talk: Talk) -> Duty {
        let first = progress.term.load(Relaxed);
        let term = if progress.standby.load(Relaxed) { u64::MAX } else { first };
        Duty { who, desks, progress, talk, term, first, refused: false, unnamed: false }
    }

    /// Until `stop` is closed.
    pub fn run(mut self, stop: Receiver<()>) {
        let mut pause = EVERY;
        while stop.recv_timeout(pause) == Err(RecvTimeoutError::Timeout) {
            pause = EVERY;
            let p = &self.progress;
            if !p.standby.load(Relaxed) && !p.fenced.load(Relaxed) && self.step() {
                pause = Duration::ZERO;
            }
        }
    }

    fn seen(&self) -> Seen {
        let all = self.desks.each(|s| s.pair());
        let all: Vec<_> = all.into_iter().flatten().collect();
        Seen {
            healthy: all.iter().all(|p| p.live && !p.alone && !p.blocked),
            ready: all.iter().all(|p| p.ready),
            blocked: all.iter().any(|p| p.blocked),
            regressed: all.iter().any(|p| p.regressed),
            seed: self.progress.record.seed_wanted.load(Relaxed),
        }
    }

    /// Whether an answer changed something, so that the next request need not wait.
    fn step(&mut self) -> bool {
        let term = self.progress.term.load(Relaxed);
        if std::mem::replace(&mut self.term, term) != term {
            self.talk.promoted();
        }
        let seen = self.seen();
        let Some(request) = self.talk.next(seen) else { return false };
        let (verb, after) = match request {
            Ask::NotReady { after, .. } => ("NOTREADY", after),
            Ask::Ready { after } => {
                self.progress.record.alone(term, false);
                ("READY", after)
            }
        };
        let said = self.who.first(&format!("{verb} {} {term}{} after={after}", self.who.space, self.who.group));
        let mut said = said.unwrap_or_default();
        let mut heard = heard(request, &said);
        if let (Ask::NotReady { .. }, Heard::Ok(v)) = (request, heard)
            && !self.progress.record.is_named(term)
            && let Err(why) = self.who.name(term)
        {
            (heard, said) = (Heard::Unnamed(v), why);
        }
        let did = self.talk.heard(request, heard);
        match did {
            Did::NotReady(v) => {
                self.progress.record.name(term);
                self.progress.record.alone(term, true);
                self.progress.record.seed_wanted.store(false, Relaxed);
                self.refused = false;
                match request {
                    Ask::NotReady { why: Why::Blocked, .. } => {
                        say(format_args!("witness: NOT READY recorded; writes wait for the standby"))
                    }
                    Ask::NotReady { why, .. } => {
                        let why = match why {
                            Why::Regressed => "the standby lost acknowledged records",
                            Why::Seed => "a seed is asked for",
                            _ if term == self.first => "this primary started",
                            _ => "this primary was promoted",
                        };
                        say(format_args!("witness: recorded NOT READY ({why}) at v={v}"));
                    }
                    Ask::Ready { .. } => unreachable!("NOT READY was asked for"),
                }
            }
            Did::Old(v) => say(format_args!(
                "witness: NOTREADY answered with v={v}, not above v={}; asking again",
                self.talk.newest()
            )),
            Did::Ready => say(format_args!("witness: standby back in sync (READY after v={after})")),
            Did::Again => say(format_args!("witness: READY after v={after} refused ({said}); NOT READY again first")),
            Did::Withdraw => {
                self.progress.record.withdraw();
                self.progress.fenced.store(true, std::sync::atomic::Ordering::Release);
                say(format_args!("witness: this primary's term was replaced; withdrawn"));
            }
            Did::Nothing => match request {
                Ask::NotReady { why: Why::Blocked, .. } if said.starts_with("NO") && !self.refused => {
                    self.refused = true;
                    say(format_args!("witness: refused ({said}); durable writes wait"));
                }
                Ask::NotReady { why, .. }
                    if why != Why::Blocked && !self.unnamed && !self.progress.record.is_named(term) =>
                {
                    self.unnamed = true;
                    let why = if said.is_empty() { "no answer" } else { &said };
                    say(format_args!(
                        "witness: this primary is not on record yet ({why}); no client is answered until it is"
                    ));
                }
                _ => {}
            },
        }
        !matches!(did, Did::Nothing | Did::Old(_))
    }
}

fn heard(asked: Ask, said: &str) -> Heard {
    let version = |v: &str| {
        let digits = v.bytes().take_while(u8::is_ascii_digit).count();
        v[..digits].parse().unwrap_or(0)
    };
    let after = |start: &str| said.strip_prefix(start).map(version);
    match asked {
        _ if said.is_empty() => Heard::Nothing,
        _ if said.starts_with("NO term") => Heard::Replaced,
        _ if said.starts_with("OK v=") => Heard::Ok(after("OK v=").unwrap_or(0)),
        Ask::NotReady { .. } if said.starts_with("NO ready since v=") => {
            Heard::ReadySince(after("NO ready since v=").unwrap_or(0))
        }
        Ask::Ready { .. } if said.starts_with("NO not ready since") => Heard::NotReadySince,
        _ => Heard::No,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::each::{each, near, scar};

    /// What a witness says is an answer only as a whole, and a number in it that is none counts as 0: below every other.
    #[test]
    fn what_a_witness_says_is_taken_by_its_words() {
        const SAID: [&str; 8] = [
            "SLOT 41 11112222 7 1 0 1 a:1 b:2",
            "OK v=41",
            "NO ready since v=41",
            "NO not ready since v=41",
            "NO term 9",
            "NO",
            "",
            "OK",
        ];
        each(
            |_| (),
            |(), _, rng| {
                let real = SAID[rng.below(8) as usize];
                let mut b = real.replace("41", &near(41, rng).to_string()).into_bytes();
                if !b.is_empty() && rng.chance(70) {
                    let end = b.len();
                    scar(&mut b, (0, end), rng);
                }
                b.truncate(if rng.chance(10) { rng.below(1 + b.len() as u64) as usize } else { usize::MAX });
                let said = String::from_utf8_lossy(&b);
                let w: Vec<&str> = said.split_ascii_whitespace().collect();
                let plain = |v: &str| {
                    let v = v.strip_prefix('+').unwrap_or(v);
                    Some(v).filter(|v| v.bytes().all(|c| c.is_ascii_digit()))?.parse::<u64>().ok()
                };
                let want = (w.len() > 8 && w[0] == "SLOT").then(|| plain(w[1]).zip(plain(w[3]))).flatten();
                let got = named(&said);
                assert_eq!(got.as_ref().map(|n| (n.version, n.term)), want, "{said:?}");
                if let Some(n) = got {
                    assert!(n.space == w[2] && n.here == (w[4] == w[6]), "{said:?}");
                }
                let at = |start: &str| {
                    let digits: String = said[start.len()..].chars().take_while(char::is_ascii_digit).collect();
                    digits.parse().unwrap_or(0)
                };
                for asked in [Ask::NotReady { why: Why::Unknown, after: 3 }, Ask::Ready { after: 3 }] {
                    let ready = matches!(asked, Ask::Ready { .. });
                    let want = match () {
                        _ if said.is_empty() => Heard::Nothing,
                        _ if said.starts_with("NO term") => Heard::Replaced,
                        _ if said.starts_with("OK v=") => Heard::Ok(at("OK v=")),
                        _ if said.starts_with("NO ready since v=") && !ready => {
                            Heard::ReadySince(at("NO ready since v="))
                        }
                        _ if said.starts_with("NO not ready since") && ready => Heard::NotReadySince,
                        _ => Heard::No,
                    };
                    assert_eq!(heard(asked, &said), want, "{said:?}");
                }
            },
        );
    }
}
