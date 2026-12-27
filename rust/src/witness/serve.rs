//! The witness's requests: Paxos messages from its peers, the cluster's placement map, and test hooks.

use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::thread;
use std::time::Duration;

use super::Line;
use super::net::{read_line, write_line};
use super::paxos::{Node, SAVE_STEPS, Value};

const PLACEMENT: &[u8] = b"placement";

pub struct Witness {
    pub paxos: Node,
    pub debug: bool,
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
        let mut l = Line(line);
        match l.word().unwrap_or_default() {
            b"PLACEMENT" => outcome(self.placement(l)),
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
            self.paxos.propose(PLACEMENT, change, |a, b| a == b, false).map(|_| b"OK".to_vec())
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

    fn debug(&self, mut l: Line) -> Result<Vec<u8>, String> {
        let debug = &self.paxos.debug;
        let what = l.word().unwrap_or_default();
        let mut number = || l.number().ok_or("bad request");
        match what {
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
                let r = self.paxos.propose(machine, |_| Ok(body.to_vec()), |a, b| a == b, false);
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

fn required(l: Line<'_>) -> Result<&[u8], String> {
    Some(l.body()).filter(|b| !b.is_empty()).ok_or("bad request".into())
}

fn outcome(r: Result<Vec<u8>, String>) -> Vec<u8> {
    r.unwrap_or_else(|why| format!("NO {why}").into_bytes())
}
