//! The witness's requests: Paxos messages from its peers, the nodes' readiness, the cluster's
//! placement map and mint lease blocks, and test hooks.

use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::thread;
use std::time::{Duration, Instant};

use super::ha::{Holds, Watching};
use super::net::{read_line, write_line};
use super::paxos::{Node, SAVE_STEPS, Value};
use super::{Line, random_u64};
use crate::trace::{self, Caller};

const PLACEMENT: &[u8] = b"placement";
const LEASES: &[u8] = b"leases";
/// Blocks start above every lease a space once minted from its own counter.
const FIRST_BLOCK_LEASE: u64 = 1 << 32;
const LEASE_LIMIT: u64 = (1 << 56) - 1;
const MAX_BLOCK: u64 = 1 << 32;

pub struct Witness {
    pub paxos: Node,
    pub watching: Watching,
    pub debug: bool,
    pub holds: Holds,
    pub start: Instant,
}

impl Witness {
    pub fn serve(self: Arc<Self>, listener: TcpListener) -> ! {
        loop {
            match listener.accept() {
                Ok((s, _)) => {
                    let w = Arc::clone(&self);
                    // A thread that cannot start drops the connection: the caller asks again.
                    let _ = thread::Builder::new().spawn(move || w.connection(s));
                }
                Err(_) => thread::sleep(Duration::from_millis(10)),
            }
        }
    }

    fn connection(&self, mut s: TcpStream) {
        let reply = match read_line(&mut s, Duration::from_millis(500)) {
            Ok(line) => self.answer(&line),
            Err(_) => b"NO bad request".to_vec(),
        };
        let _ = write_line(&mut s, &reply);
    }

    fn answer(&self, line: &[u8]) -> Vec<u8> {
        let _caller = trace::on().then(|| Caller::enter(&format!("serve {}", trace::verb(line))));
        let mut l = Line(line);
        match l.word().unwrap_or_default() {
            b"PLACEMENT" => outcome(self.placement(l)),
            b"LEASES" => outcome(self.leases(l)),
            verb @ (b"DEGRADE" | b"NOTREADY" | b"SYNCED" | b"READY") => self.readiness(verb, l),
            b"SLOT" => outcome(self.slot(l)),
            b"DEBUG" if self.debug => outcome(self.debug(l)),
            // No certificate: this build has no TLS.
            b"HEALTH" => b"OK cert_days=-1".to_vec(),
            verb => self.paxos.handle(verb, l).unwrap_or_else(|| b"NO unknown request".to_vec()),
        }
    }

    /// PLACEMENT GET          -> MAP BODY | NONE       a majority read, may be behind
    /// PLACEMENT SYNC [MOVE]  -> STATE VERSION BODY    linearizable
    /// PLACEMENT INIT BODY    -> OK                    once; the same body again is OK
    /// PLACEMENT CAS V BODY   -> OK | NO version N     BODY becomes version V+1 if V is the latest
    fn placement(&self, mut l: Line) -> Result<Vec<u8>, String> {
        let propose = |body: &[u8], check: &dyn Fn(&Value) -> Result<(), String>| {
            let change = |base: &Value| check(base).map(|()| body.to_vec());
            self.paxos.propose(PLACEMENT, change, false).map(|_| b"OK".to_vec())
        };
        match l.word() {
            Some(b"GET") => {
                let v = self.paxos.read_latest(PLACEMENT).ok_or("no quorum")?;
                Ok(if v.body.is_empty() { b"NONE".to_vec() } else { [b"MAP ", &v.body[..]].concat() })
            }
            Some(b"SYNC") => {
                let v = self.paxos.read_linear(PLACEMENT).ok_or("no quorum")?;
                Ok([b"STATE ", &v.text()[..]].concat())
            }
            Some(b"CAS") => {
                let at = l.number().filter(|at| *at != 0).ok_or("bad request")?;
                propose(required(l)?, &|base| {
                    if base.version == at { Ok(()) } else { Err(format!("version {}", base.version)) }
                })
            }
            Some(b"INIT") => {
                let body = required(l)?;
                propose(body, &|base| {
                    let free = base.body.is_empty() || base.body == body;
                    if free { Ok(()) } else { Err("already initialised".into()) }
                })
            }
            _ => Err("bad request".into()),
        }
    }

    /// LEASES TAKE COUNT  -> BLOCK LO HI ID    the leases [LO, HI), given to no one else
    /// LEASES ID          -> ID X              the authority's permanent identity
    fn leases(&self, mut l: Line) -> Result<Vec<u8>, String> {
        let count = match l.word() {
            Some(b"TAKE") => l.number().filter(|n| (1..=MAX_BLOCK).contains(n)).ok_or("bad request")?,
            Some(b"ID") => 0,
            _ => return Err("bad request".into()),
        };
        let fresh_id = random_u64() | 1;
        // Without the tag, two witnesses taking a block from one base would propose the same body and both
        // be told it was chosen.
        let tag = random_u64();
        let (mut lo, mut id) = (0, 0);
        let change = |base: &Value| {
            let (next, known) = lease_state(&base.body).ok_or("bad state")?;
            (lo, id) = (next, known.unwrap_or(fresh_id));
            let end = lo.checked_add(count).filter(|end| *end <= LEASE_LIMIT).ok_or("lease space exhausted")?;
            Ok(format!("next {end} id {id:016x} by {tag}").into_bytes())
        };
        self.paxos.propose(LEASES, change, false)?;
        Ok(if count == 0 { format!("ID {id:016x}") } else { format!("BLOCK {lo} {} {id:016x}", lo + count) }.into())
    }

    fn debug(&self, mut l: Line) -> Result<Vec<u8>, String> {
        let debug = &self.paxos.debug;
        let what = l.word().unwrap_or_default();
        let mut number = || l.number().ok_or("bad request");
        match what {
            b"HOLD" => self.holds.hold(),
            b"RELEASE" => return Ok(format!("OK released {}", self.holds.release()).into_bytes()),
            b"HELD" => {
                let (now, total) = self.holds.counts();
                return Ok(format!("HELD {now} {total}").into_bytes());
            }
            b"PROMOTE-GATE" => self.holds.gate(number()? != 0),
            b"SKIP-COMMIT" => debug.skip_commits.store(number()? as u32, Relaxed),
            b"STALL-PROMISE" => {
                debug.stall_ms.store(number()?, Relaxed);
                debug.stalls.store(number()? as u32, Relaxed);
            }
            b"CLOCK-OFFSET-MS" => {
                let ms = l.word().and_then(|w| str::from_utf8(w).ok()?.parse().ok()).ok_or("bad request")?;
                debug.clock_offset_ms.store(ms, Relaxed);
            }
            b"SET-COUNTER" => self.paxos.set_counter(number()?),
            b"FAIL-PERSIST" => {
                let step = l.word().and_then(|w| SAVE_STEPS.iter().position(|s| s.as_bytes() == w));
                self.paxos.fail_save(step.ok_or("bad request")?, l.number().unwrap_or(0) as u32);
            }
            b"NEXT-BALLOT" => return Ok(format!("BALLOT {}", self.paxos.next_ballot()).into_bytes()),
            b"PROPOSE" => {
                let machine = l.word().filter(|m| m.starts_with(b"debug/")).ok_or("bad request")?;
                let body = l.word().ok_or("bad request")?;
                *debug.ballots.lock().unwrap() = Some(Vec::new());
                let r = self.paxos.propose(machine, |_| Ok(body.to_vec()), false);
                let used: Vec<_> =
                    debug.ballots.lock().unwrap().take().unwrap_or_default().iter().map(u64::to_string).collect();
                let r = r.map_or_else(|why| format!("NO {why}"), |v| format!("OK v={v}"));
                return Ok(format!("{r} ballots={}", used.join(",")).into_bytes());
            }
            _ => return Err("bad request".into()),
        }
        Ok(b"OK".to_vec())
    }
}

/// The first lease never handed out and the authority's identity, from "next N id X by TAG". A state from
/// before identities has none: it gets one at its next round.
fn lease_state(body: &[u8]) -> Option<(u64, Option<u64>)> {
    if body.is_empty() {
        return Some((FIRST_BLOCK_LEASE, None));
    }
    let mut l = Line(body);
    let next = l.word().filter(|w| *w == b"next").and_then(|_| l.number())?;
    let id = match l.word() {
        None | Some(b"by") => 0,
        Some(b"id") => u64::from_str_radix(str::from_utf8(l.word()?).ok()?, 16).ok()?,
        _ => return None,
    };
    Some((next, Some(id).filter(|id| *id != 0)))
}

fn required(l: Line<'_>) -> Result<&[u8], String> {
    Some(l.body()).filter(|b| !b.is_empty()).ok_or("bad request".into())
}

fn outcome(r: Result<Vec<u8>, String>) -> Vec<u8> {
    r.unwrap_or_else(|why| format!("NO {why}").into_bytes())
}
