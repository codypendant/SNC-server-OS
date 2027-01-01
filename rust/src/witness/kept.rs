//! One connection to a control member that carries request after request, in TLS mode only
//! (docs/KEPT_CONNECTIONS_MOVE_PATH_PROPOSAL.md). `SNC_HA_KEEP=0`: each request has its own.

use std::io::{self, ErrorKind};
use std::net::SocketAddrV4;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant, SystemTime};

use super::net::{ask, exchange};
use crate::sys::reset_on_close;
use crate::tls::{self, Stream};
use crate::trace;

/// Given up before the other end does after 30 s.
const IDLE: Duration = Duration::from_secs(20);
const RETRY: Duration = Duration::from_secs(60);

static ON: LazyLock<bool> = LazyLock::new(|| std::env::var_os("SNC_HA_KEEP").is_none_or(|v| v != "0"));

pub struct Kept {
    pub to: SocketAddrV4,
    line: Mutex<State>,
}

#[derive(Default)]
struct State {
    link: Option<Link>,
    /// Never 0 again, so that no connection sees the number of a request on another.
    seq: u64,
    /// The other end refused to keep one: not asked again before this.
    wait: Option<Instant>,
}

struct Link {
    s: Stream,
    until: SystemTime,
    idle: Instant,
    answered: bool,
}

impl Link {
    fn dial(to: SocketAddrV4, by: Instant) -> Option<Link> {
        let dialed = || {
            let mut s = tls::dial(to, by).ok()?;
            let until = s.kept_until();
            if until <= SystemTime::now() {
                return None;
            }
            let kept = exchange(&mut s, b"KEEP 1", by).ok()? == b"OK keep";
            kept.then_some(Link { s, until, idle: Instant::now(), answered: false })
        };
        let link = dialed();
        trace::asked(b"KEEP 1", to.port(), "handshake", link.is_some());
        link
    }

    fn usable(&self, port: u16) -> bool {
        let quiet = || {
            let s = self.s.socket();
            s.set_nonblocking(true)?;
            let heard = s.peek(&mut [0]);
            s.set_nonblocking(false)?;
            heard.map(|_| ())
        };
        self.idle.elapsed() < IDLE
            && !self.s.holds()
            && quiet().is_err_and(|e| e.kind() == ErrorKind::WouldBlock)
            && self.s.may_stay(self.until, &format!("to port {port}"))
    }

    fn ask(&mut self, seq: u64, line: &[u8], by: Instant) -> io::Result<Vec<u8>> {
        let said = exchange(&mut self.s, &[format!("K {seq} ").as_bytes(), line].concat(), by)?;
        let reply = said.strip_prefix(format!("{seq} ").as_bytes()).ok_or(ErrorKind::InvalidData)?;
        (self.idle, self.answered) = (Instant::now(), true);
        Ok(reply.to_vec())
    }
}

impl Kept {
    pub fn new(to: SocketAddrV4) -> Kept {
        Kept { to, line: Mutex::default() }
    }

    /// As `net::ask`, which it is while another request has the connection or there is none to be had.
    pub fn ask(&self, line: &[u8], timeout: Duration) -> io::Result<Vec<u8>> {
        let by = Instant::now() + timeout;
        let alone = || ask(self.to, line, by.saturating_duration_since(Instant::now()));
        let Some(mut held) = self.line.try_lock().ok().filter(|_| *ON && tls::on()) else { return alone() };
        let port = self.to.port();
        let give_up = |l: Link| {
            let _ = reset_on_close(l.s.socket());
        };
        if let Some(l) = held.link.take_if(|l| !l.usable(port)) {
            give_up(l);
        }
        if held.link.is_none() && held.wait.is_none_or(|w| Instant::now() >= w) {
            held.link = Link::dial(self.to, by);
            held.wait = held.link.is_none().then(|| Instant::now() + RETRY);
        }
        let Some(mut link) = held.link.take() else {
            drop(held);
            return alone();
        };
        held.seq += 1;
        let before = link.answered;
        let reply = link.ask(held.seq, line, by);
        trace::asked(line, port, "kept", reply.is_ok());
        if reply.as_ref().is_ok_and(|r| r != b"NO bad request" && r != b"NO unknown request") {
            held.link = Some(link);
            return reply;
        }
        give_up(link);
        drop(held);
        // The other end may have closed it just now. Only a read may be asked twice.
        if before && reply.is_err() && line.starts_with(b"READ ") { alone() } else { reply }
    }
}
