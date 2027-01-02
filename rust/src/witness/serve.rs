//! The witness's requests: Paxos messages from its peers, the nodes' readiness, the cluster's
//! placement map and mint lease blocks, and test hooks.

use std::collections::BTreeMap;
use std::net::{Ipv4Addr, TcpListener};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use super::ha::{Holds, Watching};
use super::net::{read_line, write_line};
use super::paxos::{Node, SAVE_STEPS, Value};
use super::{Line, random_u64};
use crate::tls::{self, Accepted, Chan, Port};
use crate::trace::{self, Caller};

const PLACEMENT: &[u8] = b"placement";
const LEASES: &[u8] = b"leases";
/// Blocks start above every lease a space once minted from its own counter.
const FIRST_BLOCK_LEASE: u64 = 1 << 32;
pub const LEASE_LIMIT: u64 = (1 << 56) - 1;
pub const MAX_BLOCK: u64 = 1 << 32;

pub struct Witness {
    pub paxos: Node,
    pub watching: Watching,
    pub debug: bool,
    pub holds: Holds,
    pub start: Instant,
}

const KEPT_IDLE: Duration = Duration::from_secs(30);
const KEPT_EACH: usize = 8;

/// One of the kept connections from an address.
struct Kept(Ipv4Addr);

static KEPT: Mutex<BTreeMap<Ipv4Addr, usize>> = Mutex::new(BTreeMap::new());

impl Kept {
    fn enter(from: Ipv4Addr) -> Option<Kept> {
        let mut all = KEPT.lock().unwrap();
        let n = all.entry(from).or_default();
        (*n < KEPT_EACH).then(|| {
            *n += 1;
            Kept(from)
        })
    }
}

impl Drop for Kept {
    fn drop(&mut self) {
        let mut all = KEPT.lock().unwrap();
        let left = all[&self.0] - 1;
        if left == 0 {
            all.remove(&self.0)
        } else {
            all.insert(self.0, left)
        };
    }
}

/// `K SEQ LINE` of a kept connection.
fn numbered(line: &[u8]) -> Option<(&[u8], &[u8])> {
    let rest = line.strip_prefix(b"K ")?;
    let (seq, l) = rest.split_at(rest.iter().position(|c| *c == b' ')?);
    (!seq.is_empty() && seq.iter().all(u8::is_ascii_digit)).then_some((seq, &l[1..]))
}

impl Witness {
    pub fn serve(self: Arc<Self>, listener: TcpListener) -> ! {
        let port = Port::new(listener, "witness", Chan::Witness, tls::MEMBER | tls::OPERATOR);
        let mut port = port.expect("a poll for the port");
        loop {
            match port.accept() {
                Ok(one) => {
                    let w = Arc::clone(&self);
                    // A thread that cannot start drops the connection: the caller asks again.
                    let _ = thread::Builder::new().spawn(move || w.connection(one));
                }
                Err(_) => thread::sleep(Duration::from_millis(10)),
            }
        }
    }

    fn connection(&self, mut c: Accepted) {
        let reply = match read_line(&mut c.s, Duration::from_millis(500)) {
            Ok(line) if line == b"KEEP 1" && tls::on() && c.peer.role == tls::MEMBER => return self.keep(c),
            Ok(line) => self.answer(&line, c.peer.role),
            Err(_) => Some(b"NO bad request".to_vec()),
        };
        if let Some(reply) = reply {
            let _ = write_line(&mut c.s, &reply);
        }
    }

    /// One request after another, `K SEQ LINE`, each answered `SEQ REPLY` (docs/KEPT_CONNECTIONS_MOVE_PATH_PROPOSAL.md).
    fn keep(&self, mut c: Accepted) {
        let until = c.s.kept_until();
        let Some(_one) = Kept::enter(c.from).filter(|_| until > SystemTime::now()) else {
            let _ = write_line(&mut c.s, b"NO keep full");
            return;
        };
        let mut sent = write_line(&mut c.s, b"OK keep");
        while sent.is_ok()
            && let Ok(line) = read_line(&mut c.s, KEPT_IDLE)
            && c.s.may_stay(until, "on the witness port")
        {
            let Some((seq, l)) = numbered(&line) else { return };
            let Some(reply) = self.answer(l, c.peer.role) else { return };
            sent = write_line(&mut c.s, &[seq, b" ", &reply].concat());
        }
    }

    /// None: no reply. Only a member may ask what an acceptor is asked.
    fn answer(&self, line: &[u8], role: u8) -> Option<Vec<u8>> {
        let verb = Line(line).word().unwrap_or_default();
        let acceptor = matches!(verb, b"PREPARE" | b"ACCEPT" | b"COMMIT");
        (!tls::on() || role == tls::MEMBER || !acceptor).then(|| self.reply(line))
    }

    fn reply(&self, line: &[u8]) -> Vec<u8> {
        let _caller = trace::on().then(|| Caller::enter(&format!("serve {}", trace::verb(line))));
        let mut l = Line(line);
        match l.word().unwrap_or_default() {
            b"PLACEMENT" => outcome(self.placement(l)),
            b"LEASES" => outcome(self.leases(l)),
            verb @ (b"DEGRADE" | b"NOTREADY" | b"SYNCED" | b"READY") => self.readiness(verb, l),
            b"SLOT" => outcome(self.slot(l)),
            b"DEBUG" if self.debug => outcome(self.debug(l)),
            b"HEALTH" => format!("OK cert_days={}", tls::cert_days()).into_bytes(),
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
                let v = self.paxos.read_latest(PLACEMENT, false).ok_or("no quorum")?;
                Ok(if v.body.is_empty() { b"NONE".to_vec() } else { [b"MAP ", &v.body[..]].concat() })
            }
            Some(b"SYNC") => {
                let v = self.paxos.read_linear(PLACEMENT, l.word() == Some(b"MOVE")).ok_or("no quorum")?;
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
