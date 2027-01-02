//! The primary's end of a replication link (docs/REPLICATION.md; src/core/replication.cpp, Sender): it dials the
//! standby's shard, sends each flush's records as the flush begins, and knows what the standby holds. Names are resolved
//! and dialed, and the log read again, on threads of their own: nothing here makes the shard wait.

use std::collections::VecDeque;
use std::io::{self, ErrorKind, Read, Write};
use std::mem::{replace, take};
use std::net::{Ipv4Addr, SocketAddr, TcpStream, ToSocketAddrs};
use std::os::fd::AsRawFd;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{self, Receiver, channel};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::conn::Waker;
use crate::id::le64;
use crate::replica::{
    AUTHORITY, About, HEADER, HELLO, HISTORY, LEASE as LENT, MAGIC, PING, PROVEN, RECORDS, TERM, u32_at, waits,
};
use crate::sys::{EPOLLIN, EPOLLOUT, Epoll, boot_ns, pin_to, set_nice};
use crate::tls::{self, Chan, Stream};
use crate::wal::{self, Chunk};

const ANSWER: usize = 32;
const MS: u64 = 1_000_000;
const RETRY: u64 = 100 * MS;
const REFUSED_RETRY: u64 = 1000 * MS;
/// How long a standby grants from a ping on, and the part of it that a primary counts on, as their clocks may differ.
pub(crate) const LEASE: u64 = 1000 * MS;
const LEASE_HERE: u64 = LEASE / 10 * 9;
const PING_EVERY: u64 = LEASE / 4;
/// Sent in one turn of the shard.
const TURN: usize = 4 << 20;
/// Of records from the disk: a frame, and how much is read ahead.
const DISK_FRAME: u64 = 1 << 20;
const DISK_AHEAD: usize = 16 << 20;

/// Tests only (DEBUG REPL-PAUSE, DEBUG CATCHUP-STALL): nothing more is sent; the disk is not read.
pub static PAUSED: AtomicBool = AtomicBool::new(false);
pub static STALLED: AtomicBool = AtomicBool::new(false);

/// How a primary keeps its standby.
#[derive(Clone)]
pub struct Replica {
    pub host: String,
    /// In its certificate, with TLS.
    pub name: String,
    /// Shard s is on this port plus s.
    pub port: u16,
    /// An OK waits for the standby.
    pub sync: bool,
    /// How long a standby may be silent, and then how long this primary waits before it goes on alone. Zero: for ever.
    pub timeout: Duration,
    /// Witnesses decide who serves: it never goes on alone, and serves only while no other primary can.
    pub witnessed: bool,
    /// Bytes of records a shard keeps in memory for a standby that lacks them.
    pub retain: u64,
    /// Bytes per second that a standby gets from the disk. 0: as fast as it goes.
    pub catchup: u64,
    /// Where the disk is read: the CPUs this process had before its shards took theirs.
    pub cpus: Vec<usize>,
}

/// Of the readers of the disk, in the whole process.
#[derive(Default)]
pub struct ReadGauges {
    pub now: AtomicU64,
    pub queued: AtomicU64,
    pub queued_peak: AtomicU64,
    pub started: AtomicU64,
    pub cancelled: AtomicU64,
}

pub static READS: ReadGauges = ReadGauges {
    now: AtomicU64::new(0),
    queued: AtomicU64::new(0),
    queued_peak: AtomicU64::new(0),
    started: AtomicU64::new(0),
    cancelled: AtomicU64::new(0),
};

pub(crate) struct Sender {
    about: About,
    to: Replica,
    epoll: Epoll,
    waker: Waker,
    dial: mpsc::Sender<()>,
    dialed: Receiver<Result<Stream, NoLink>>,
    /// To the thread that reads the disk.
    jobs: mpsc::Sender<Arc<Job>>,
    state: State,
    /// Records the standby may lack, oldest first.
    kept: VecDeque<Kept>,
    kept_bytes: u64,
    /// The LSN after the last one of `kept`, or that would be its first.
    next: u64,
    /// What a standby has acknowledged, on any link. It only grows.
    acked: u64,
    /// What the standby of the last link had shown to hold when that ended.
    left: u64,
    /// A standby came back without records it had acknowledged.
    regressed: bool,
    /// The standby lacks records that are gone, or holds others: it needs a copy.
    lost: bool,
    /// A standby has a newer term: this primary was replaced.
    fenced: bool,
    /// Since when there is no link. None: there is one, or none was tried.
    down_since: Option<u64>,
    /// Until when the standby lets no other primary serve.
    lease_until: u64,
    lends: bool,
    /// See `prove`.
    proof: Option<u64>,
    lent_until: u64,
    pace: Pace,
    shipped: Shipped,
}

/// Bytes sent over every link, and those of them that came from the disk.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Shipped {
    pub all: u64,
    pub from_disk: u64,
}

struct Kept {
    first: u64,
    last: u64,
    frame: Arc<Vec<u8>>,
}

enum State {
    /// Until then.
    Down(u64),
    Dialing,
    /// The Hello went out at that time.
    Asked(Stream, u64, [u8; ANSWER], usize),
    Live(Box<Link>),
}

/// Why there is no link, or no more.
enum NoLink {
    Gone,
    Silent {
        since: u64,
        what: &'static str,
    },
    /// Why TLS, or its absence, forbids it, and when to try again.
    NotMade {
        ip: Ipv4Addr,
        why: String,
        again: u64,
    },
    Refused(&'static str),
    Fenced,
    /// It has records this primary does not, beyond that LSN if it is known.
    Diverged(Option<u64>),
    Reclaimed,
}

struct Link {
    s: Stream,
    input: [u8; 4 * ANSWER],
    have: usize,
    /// What the standby has shown on this link to hold.
    acked: u64,
    /// What it says it holds, until the disk shows that its last record is ours.
    claims: Option<u64>,
    /// The last record of the log when the link came up: OKs for these did not wait for this standby.
    before: u64,
    /// The last record of the frames begun, and of those of which something went out.
    sent: u64,
    owed: u64,
    out: Option<Out>,
    job: Option<Reading>,
    /// When it last did what it owed.
    progress: u64,
    ping_at: u64,
    ping_sent: u64,
    ping_acked: u64,
    /// The time in the standby's last request to serve reads, until it is answered.
    asked: u64,
    /// The standby was told that it holds everything.
    told: bool,
    watched: u32,
    /// The rate allows nothing more for now.
    paced: bool,
}

/// A frame on its way.
struct Out {
    frame: Arc<Vec<u8>>,
    off: usize,
    /// 0: it has no records.
    last: u64,
    from_disk: bool,
}

/// A token bucket.
#[derive(Default)]
struct Pace {
    rate: u64,
    tokens: u64,
    at: u64,
}

impl Pace {
    /// How much may go out now: what the time since the last call allows, at most 10 ms of it.
    fn refill(&mut self, now: u64) -> u64 {
        if self.rate == 0 {
            return u64::MAX;
        }
        if self.at == 0 {
            self.at = now;
        }
        let nanos = |n: u64, by: u64, of: u64| (u128::from(n) * u128::from(by) / u128::from(of)) as u64;
        let add = nanos(now - self.at, self.rate, 1_000_000_000);
        if add != 0 {
            self.tokens = (self.tokens.saturating_add(add)).min((self.rate / 100).max(64 << 10));
            self.at += nanos(add, 1_000_000_000, self.rate);
        }
        self.tokens
    }
}

/// Records [from, to) wanted from the disk.
struct Job {
    from: u64,
    to: u64,
    /// The checksum that record `from - 1` must have; 0: any.
    crc: u32,
    cancelled: AtomicBool,
    shelf: Mutex<Shelf>,
    room: Condvar,
}

#[derive(Default)]
struct Shelf {
    /// With the last LSN of each.
    frames: VecDeque<(u64, Vec<u8>)>,
    bytes: usize,
    end: Option<End>,
}

#[derive(Clone, Copy)]
enum End {
    Whole,
    /// Record `from - 1` is another.
    Other,
    Gone,
}

impl Job {
    /// False: nobody wants more.
    fn push(&self, last: u64, frame: Vec<u8>) -> bool {
        let shelf = self.shelf.lock().unwrap();
        let full = |s: &mut Shelf| s.bytes >= DISK_AHEAD && !self.cancelled.load(Relaxed);
        let mut shelf = self.room.wait_while(shelf, full).unwrap();
        if self.cancelled.load(Relaxed) {
            return false;
        }
        shelf.bytes += frame.len();
        let queued = READS.queued.fetch_add(frame.len() as u64, Relaxed) + frame.len() as u64;
        READS.queued_peak.fetch_max(queued, Relaxed);
        shelf.frames.push_back((last, frame));
        true
    }

    fn cancel(&self) {
        let mut shelf = self.shelf.lock().unwrap();
        self.cancelled.store(true, Relaxed);
        READS.queued.fetch_sub(shelf.bytes as u64, Relaxed);
        *shelf = Shelf::default();
        self.room.notify_all();
    }

    /// The next frame, or the end once there is one.
    fn next(&self) -> Option<Result<(u64, Vec<u8>), End>> {
        let mut shelf = self.shelf.lock().unwrap();
        let Some((last, frame)) = shelf.frames.pop_front() else { return shelf.end.map(Err) };
        shelf.bytes -= frame.len();
        READS.queued.fetch_sub(frame.len() as u64, Relaxed);
        self.room.notify_all();
        Some(Ok((last, frame)))
    }

    fn read(&self, about: &About, most: u64) -> End {
        let mut frame = Vec::new();
        let (mut first, mut last, mut other) = (0, 0, false);
        let from = if self.crc == 0 { self.from } else { self.from - 1 };
        let whole = wal::read_range(&about.line.dir, about.shard, &about.uuid, from, self.to, |rec, lsn, more| {
            while STALLED.load(Relaxed) {
                thread::sleep(Duration::from_millis(1));
            }
            if self.cancelled.load(Relaxed) {
                return false;
            }
            if lsn < self.from {
                other = lsn == from && u32_at(rec, 0) != self.crc;
                return !other;
            }
            if frame.is_empty() {
                frame.extend([0; HEADER]);
                first = lsn;
            }
            last = lsn;
            frame.extend_from_slice(rec);
            // The standby takes whole groups.
            if more || (frame.len() as u64) < most {
                return true;
            }
            self.push(last, stamped(take(&mut frame), first, last))
        });
        match whole && (frame.is_empty() || self.push(last, stamped(frame, first, last))) {
            true => End::Whole,
            false if other => End::Other,
            false => End::Gone,
        }
    }
}

/// Wanted as long as this lives.
struct Reading(Arc<Job>);

impl Drop for Reading {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

/// One reader of the disk for each shard, with one job at a time.
fn reader(about: About, most: u64, cpus: Vec<usize>, jobs: Receiver<Arc<Job>>, waker: Waker) {
    // It began on the shard's CPU.
    if let Err(e) = pin_to(&cpus) {
        let (shard, why) = (about.shard, wal::strerror(&e));
        eprintln!("snc: shard {shard}: catch-up reader cannot leave the shard's CPU ({why}); it stays there");
    }
    set_nice(10);
    for job in jobs {
        if job.cancelled.load(Relaxed) {
            continue;
        }
        READS.started.fetch_add(1, Relaxed);
        READS.now.fetch_add(1, Relaxed);
        let end = job.read(&about, most);
        READS.now.fetch_sub(1, Relaxed);
        if job.cancelled.load(Relaxed) {
            READS.cancelled.fetch_add(1, Relaxed);
        }
        job.shelf.lock().unwrap().end = Some(end);
        waker.wake();
    }
}

fn hello(about: &About) -> Vec<u8> {
    let history = about.line.known.lock().unwrap().history.expect("a primary has one");
    let hello = [
        &MAGIC[..],
        &about.uuid,
        &about.shard.to_le_bytes(),
        &about.shards.to_le_bytes(),
        &about.slot_crc.to_le_bytes(),
        &about.term.to_le_bytes(),
        &history,
        &about.line.authority.to_le_bytes(),
    ]
    .concat();
    assert_eq!(hello.len(), HELLO);
    hello
}

/// How a standby's shard answers a Hello.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Greeting {
    pub status: u32,
    pub next_lsn: u64,
    /// Of the record before that; 0: it does not know.
    pub last_crc: u32,
}

/// One Hello, on a connection that then goes. None: no answer.
pub(crate) fn greet(about: &About, to: &Replica, patience: Duration) -> Option<Greeting> {
    let mut s = dial(to, to.port.wrapping_add(about.shard), patience, patience).ok()?;
    s.write_all(&hello(about)).and_then(|_| s.flush()).ok()?;
    let mut a = [0; 32];
    s.read_exact_by(&mut a, Instant::now() + patience).ok().filter(|_| a[..8] == *MAGIC)?;
    Some(Greeting { status: u32_at(&a, 8), next_lsn: le64(&a[16..]), last_crc: u32_at(&a, 12) })
}

/// `shake`: how long it may take with TLS.
fn dial(to: &Replica, port: u16, timeout: Duration, shake: Duration) -> Result<Stream, NoLink> {
    let since = boot_ns();
    let gone = |_| NoLink::Gone;
    let all = (&*to.host, port).to_socket_addrs().map_err(gone)?;
    let v4 = |a| if let SocketAddr::V4(a) = a { Some(a) } else { None };
    let at = all.filter_map(v4).next().ok_or(NoLink::Gone)?;
    let no = |why: &str, again| NoLink::NotMade { ip: *at.ip(), why: why.into(), again };
    if !tls::may_dial(*at.ip()) {
        return Err(no("plaintext mode dials loopback only", REFUSED_RETRY));
    }
    if tls::on() {
        let by = Instant::now() + shake;
        let s = TcpStream::connect_timeout(&at.into(), shake).map_err(|e| {
            no(if e.kind() == ErrorKind::TimedOut { "handshake deadline" } else { "connection closed" }, RETRY)
        })?;
        s.set_nodelay(true).map_err(gone)?;
        return tls::connect(s, Chan::Repl, &to.name, by).map_err(|why| no(&why, RETRY));
    }
    let s = if timeout.is_zero() { TcpStream::connect(at) } else { TcpStream::connect_timeout(&at.into(), timeout) };
    let s = s.map_err(|e| match e.kind() {
        ErrorKind::TimedOut if !timeout.is_zero() => NoLink::Silent { since, what: "did not answer the dial" },
        _ => NoLink::Gone,
    })?;
    s.set_nodelay(true).map_err(gone)?;
    Ok(s.into())
}

/// Connects and says Hello, each time it is asked to.
fn dialer(
    to: Replica,
    port: u16,
    hello: Vec<u8>,
    asked: Receiver<()>,
    done: mpsc::Sender<Result<Stream, NoLink>>,
    waker: Waker,
) {
    let greet = || {
        let mut s = dial(&to, port, to.timeout, tls::SHAKE)?;
        // A new connection has room for it.
        s.write_all(&hello)
            .and_then(|_| s.flush())
            .and_then(|_| s.socket().set_nonblocking(true))
            .map_err(|_| NoLink::Gone)?;
        Ok(s)
    };
    while asked.recv().is_ok() && done.send(greet()).is_ok() {
        waker.wake();
    }
}

fn header(len: u32, kind: u32, first: u64, last: u64) -> Vec<u8> {
    [&len.to_le_bytes()[..], &kind.to_le_bytes(), &first.to_le_bytes(), &last.to_le_bytes()].concat()
}

/// A frame of records behind room for its header.
fn stamped(mut frame: Vec<u8>, first: u64, last: u64) -> Vec<u8> {
    let head = header((frame.len() - HEADER) as u32, RECORDS, first, last);
    frame[..HEADER].copy_from_slice(&head);
    frame
}

/// Each record of a frame: its LSN, where it begins, and its checksum.
fn records(frame: &[u8]) -> impl Iterator<Item = (u64, usize, u32)> {
    let mut at = HEADER;
    std::iter::from_fn(move || {
        let r = frame.get(at..).filter(|r| !r.is_empty())?;
        let one = (le64(&r[8..]), at, u32_at(r, 0));
        at += u32_at(r, 4) as usize;
        Some(one)
    })
}

impl Link {
    fn new(s: Stream, now: u64) -> Link {
        Link {
            s,
            input: [0; 4 * ANSWER],
            have: 0,
            acked: 0,
            claims: None,
            before: 0,
            sent: 0,
            owed: 0,
            out: None,
            job: None,
            progress: now,
            ping_at: now,
            ping_sent: 0,
            ping_acked: 0,
            asked: 0,
            told: false,
            watched: EPOLLIN,
            paced: false,
        }
    }

    /// Its last record is ours.
    fn verified(&mut self) {
        self.acked = self.acked.max(self.claims.take().unwrap_or(0));
    }

    /// Takes in the acknowledgements that are here: the latest ping answered for the first time, and how long the standby
    /// asks to serve reads, else 0.
    fn hear(&mut self) -> Result<(u64, u64), NoLink> {
        let (mut pinged, mut reads) = (0, 0);
        loop {
            match self.s.read(&mut self.input[self.have..]) {
                Ok(0) => return Err(NoLink::Gone),
                Ok(n) => self.have += n,
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) if waits(&e) => return Ok((pinged, reads)),
                Err(_) => return Err(NoLink::Gone),
            }
            let whole = self.have / ANSWER * ANSWER;
            for a in self.input[..whole].chunks(ANSWER) {
                // Until its last record is known to be ours, what it holds counts for nothing.
                if self.claims.is_none() {
                    self.acked = self.acked.max(le64(a));
                }
                pinged = pinged.max(le64(&a[24..]));
                if le64(&a[8..]) != 0 {
                    (self.asked, reads) = (self.asked.max(le64(&a[8..])), reads.max(le64(&a[16..])));
                }
            }
            if pinged <= self.ping_acked {
                pinged = 0;
            }
            self.input.copy_within(whole..self.have, 0);
            self.have -= whole;
        }
    }
}

impl Sender {
    /// `next`: the LSN of the first record that `flushed` will bring.
    pub fn new(about: About, to: Replica, next: u64) -> io::Result<Sender> {
        let (epoll, waker) = (Epoll::new()?, Waker::new()?);
        epoll.add(waker.fd(), EPOLLIN, 0)?;
        let hello = hello(&about);
        let (dial, asked) = channel();
        let (done, dialed) = channel();
        let (whom, port, wake) = (to.clone(), to.port.wrapping_add(about.shard), waker.clone());
        thread::Builder::new().name("dial".into()).spawn(move || dialer(whom, port, hello, asked, done, wake))?;
        let (jobs, wanted) = channel();
        let (who, cpus, wake) = (about.clone(), to.cpus.clone(), waker.clone());
        // A ping waits for the frame before it: at that rate, no longer than from one ping to the next.
        let most = if to.catchup == 0 { DISK_FRAME } else { DISK_FRAME.min(to.catchup / (1000 * MS / PING_EVERY)) };
        thread::Builder::new().name("catch-up".into()).spawn(move || reader(who, most, cpus, wanted, wake))?;
        Ok(Sender {
            about,
            epoll,
            waker,
            dial,
            dialed,
            jobs,
            state: State::Down(0),
            kept: VecDeque::new(),
            kept_bytes: 0,
            next,
            acked: 0,
            left: 0,
            regressed: false,
            lost: false,
            shipped: Shipped::default(),
            fenced: false,
            down_since: None,
            lease_until: 0,
            lends: false,
            proof: None,
            lent_until: 0,
            pace: Pace { rate: to.catchup, ..Pace::default() },
            to,
        })
    }

    pub fn acked(&self) -> u64 {
        self.acked
    }

    pub fn fenced(&self) -> bool {
        self.fenced
    }

    pub fn regressed(&self) -> bool {
        self.regressed
    }

    pub fn down_since(&self) -> Option<u64> {
        self.down_since
    }

    pub fn lease_until(&self) -> u64 {
        self.lease_until
    }

    /// Whether what this node acknowledges waits for the standby, so that this one may serve reads.
    pub fn lend(&mut self, yes: bool) {
        self.lends = yes;
    }

    /// Until when the standby was last let serve reads.
    pub fn lent_until(&self) -> u64 {
        self.lent_until
    }

    /// The standby holds everything up to `here`, so all that has an OK, or not. Whether it is still to be told.
    pub fn prove(&mut self, here: Option<u64>) -> bool {
        self.proof = here;
        here.is_some() && matches!(&self.state, State::Live(l) if !l.told)
    }

    pub fn kept_bytes(&self) -> u64 {
        self.kept_bytes
    }

    pub fn lost(&self) -> bool {
        self.lost
    }

    pub fn shipped(&self) -> Shipped {
        self.shipped
    }

    pub fn live(&self) -> bool {
        matches!(self.state, State::Live(_))
    }

    /// The link itself has shown that the standby holds everything up to `lsn`, and nothing is read from the disk for it.
    pub fn holds(&self, lsn: u64) -> bool {
        matches!(&self.state, State::Live(l) if l.job.is_none() && l.acked >= lsn)
    }

    /// There is a link, it reads nothing from the disk, and the standby has not lost anything.
    pub fn keeps_up(&self) -> bool {
        !self.regressed && self.holds(0)
    }

    /// It has what it had acknowledged before.
    pub fn recovered(&mut self) {
        self.regressed = false;
    }

    /// The first LSN the standby may still want from the disk: its last record's too, which shows that its log is this
    /// one. None: it can no longer be helped.
    pub fn wants_from(&self) -> Option<u64> {
        let here = if let State::Live(l) = &self.state { l.acked } else { self.left };
        (!self.lost).then_some(here.max(1))
    }

    /// What the standby has shown to hold on the link there is now.
    pub fn held(&self) -> u64 {
        if let State::Live(l) = &self.state { l.acked } else { 0 }
    }

    pub fn epoll(&self) -> &Epoll {
        &self.epoll
    }

    /// How long nothing happens here by itself.
    pub fn quiet(&self) -> Option<Duration> {
        let end = match &self.state {
            _ if self.lost || self.fenced => return None,
            State::Dialing => return None,
            State::Down(until) => *until,
            State::Asked(_, since, ..) => self.timeout_after(*since)?,
            State::Live(_) if PAUSED.load(Relaxed) => return Some(Duration::from_millis(1)),
            State::Live(l) if l.paced => return Some(Duration::from_millis(1)),
            State::Live(l) => l.ping_at.min(self.timeout_after(l.progress).unwrap_or(u64::MAX)),
        };
        Some(Duration::from_nanos(end.saturating_sub(boot_ns())))
    }

    fn timeout_after(&self, t: u64) -> Option<u64> {
        (!self.to.timeout.is_zero()).then(|| t + self.to.timeout.as_nanos() as u64)
    }

    fn overdue(&self, since: u64, now: u64) -> bool {
        self.timeout_after(since).is_some_and(|t| now >= t)
    }

    fn first(&self) -> u64 {
        self.kept.front().map_or(self.next, |k| k.first)
    }

    /// The records of a flush that has just begun; those of every flush before it are on the disk.
    pub fn flushed(&mut self, c: Chunk) {
        self.next = c.last + 1;
        self.kept_bytes += c.frame.len() as u64;
        self.kept.push_back(Kept { first: c.first, last: c.last, frame: Arc::new(stamped(c.frame, c.first, c.last)) });
        while self.kept_bytes > self.to.retain && self.kept.len() > 1 {
            self.drop_first();
        }
    }

    fn drop_first(&mut self) {
        self.kept_bytes -= self.kept.pop_front().map_or(0, |k| k.frame.len() as u64);
    }

    /// Goes on with the link. Whether there was anything to do.
    pub fn poll(&mut self) -> bool {
        if self.lost || self.fenced {
            return false;
        }
        let now = boot_ns();
        let ready = self.epoll.wait(Some(Duration::ZERO)).expect("epoll_wait");
        if ready.iter().any(|&(token, _)| token == 0) {
            self.waker.clear();
        }
        let readable = ready.iter().any(|&(token, _)| token == 1);
        let next = match replace(&mut self.state, State::Down(0)) {
            State::Down(until) if now < until => Ok((State::Down(until), false)),
            State::Down(_) => {
                self.down_since.get_or_insert(now);
                self.dial.send(()).expect("the dial thread");
                Ok((State::Dialing, true))
            }
            State::Dialing => match self.dialed.try_recv() {
                Err(_) => Ok((State::Dialing, false)),
                Ok(r) => r.and_then(|s| {
                    self.epoll.add(s.as_raw_fd(), EPOLLIN, 1).map_err(|_| NoLink::Gone)?;
                    Ok((State::Asked(s, now, [0; ANSWER], 0), true))
                }),
            },
            State::Asked(s, since, answer, have) => self.answered(s, since, answer, have, now),
            State::Live(mut l) => match self.serve(&mut l, now, readable) {
                Ok(did) => Ok((State::Live(l), did)),
                Err(why) => {
                    if l.claims.is_none() {
                        self.left = l.acked;
                    }
                    self.down_since = Some(now);
                    Err(why)
                }
            },
        };
        let (state, did) = next.unwrap_or_else(|why| (State::Down(self.no_link(why, now)), true));
        self.state = state;
        did
    }

    /// Says why, and when to try again.
    fn no_link(&mut self, why: NoLink, now: u64) -> u64 {
        let shard = self.about.shard;
        match why {
            NoLink::Gone => {}
            NoLink::Silent { since, what } => {
                eprintln!("snc: standby shard {shard} {what}: treating it as down");
                self.down_since = Some(self.down_since.map_or(since, |t| t.min(since)));
            }
            NoLink::NotMade { ip, why, again } => {
                tls::refused("replication", ip, &why, false);
                return now + again;
            }
            NoLink::Refused(why) => {
                eprintln!("snc: standby refused shard {shard} ({why})");
                return now + REFUSED_RETRY;
            }
            NoLink::Fenced => {
                eprintln!("snc: standby refused shard {shard} (this primary's term is older: it was replaced)");
                self.fenced = true;
            }
            NoLink::Diverged(at) => {
                let past = at.map_or(String::new(), |lsn| format!(" past LSN {lsn}"));
                eprintln!(
                    "snc: standby shard {shard} has records this primary does not{past} (a primary crash lost them after \
                     shipping): reseed it"
                );
                self.lost = true;
            }
            NoLink::Reclaimed => {
                eprintln!("snc: standby shard {shard} needs WAL records no longer on disk: reseed it");
                self.lost = true;
            }
        }
        now + RETRY
    }

    /// The answer to the Hello: whether this is the standby, and where it goes on.
    fn answered(
        &mut self,
        mut s: Stream,
        since: u64,
        mut answer: [u8; ANSWER],
        mut have: usize,
        now: u64,
    ) -> Result<(State, bool), NoLink> {
        match s.read(&mut answer[have..]) {
            Ok(0) => return Err(NoLink::Gone),
            Ok(n) => have += n,
            Err(e) if waits(&e) => {}
            Err(_) => return Err(NoLink::Gone),
        }
        if have < ANSWER {
            if self.overdue(since, now) {
                return Err(NoLink::Silent { since, what: "did not answer the handshake" });
            }
            return Ok((State::Asked(s, since, answer, have), false));
        }
        let (status, crc, next, authority) =
            (u32_at(&answer, 8), u32_at(&answer, 12), le64(&answer[16..]), le64(&answer[24..]));
        let here = self.about.line.authority;
        match status {
            _ if answer[..8] != *MAGIC => {
                return Err(NoLink::Refused("another replication version: a mixed pair does not run"));
            }
            0 if authority == here => {}
            0 | AUTHORITY => return Err(NoLink::Refused("it names another lease authority than this primary")),
            TERM => return Err(NoLink::Fenced),
            HISTORY => return Err(NoLink::Refused("it holds another history than this primary: reseed it")),
            _ => {
                return Err(NoLink::Refused(
                    "another space or shard count, or a copy from before the count changed: reseed it",
                ));
            }
        }
        self.about.line.verify();
        let mut l = Box::new(Link::new(s, now));
        self.place(&mut l, next.max(1), crc)?;
        self.acked = self.acked.max(l.acked);
        self.down_since = None;
        Ok((State::Live(l), true))
    }

    /// Where the link goes on for a standby whose log ends before `next` with a record of that checksum.
    fn place(&mut self, l: &mut Link, next: u64, crc: u32) -> Result<(), NoLink> {
        let tail = next - 1;
        if tail < self.acked {
            let (shard, acked) = (self.about.shard, self.acked);
            eprintln!(
                "snc: standby shard {shard} came back at LSN {tail}, below the acknowledged {acked}: not ready until it \
                 catches up"
            );
            self.regressed = true;
        }
        if next > self.next {
            return Err(NoLink::Diverged(Some(self.next - 1)));
        }
        (l.sent, l.claims, l.before) = (tail, Some(tail), self.next - 1);
        if tail != 0 && crc != 0 {
            if tail < self.first() {
                self.read(l, self.first(), crc);
                return Ok(());
            }
            let ours = self.holding(tail).and_then(|k| records(&k.frame).find(|r| r.0 == tail));
            if ours.is_some_and(|r| r.2 != crc) {
                return Err(NoLink::Diverged(Some(tail - 1)));
            }
        }
        l.verified();
        Ok(())
    }

    /// Of the records in memory, those with this LSN.
    fn holding(&self, lsn: u64) -> Option<&Kept> {
        self.kept.get(self.kept.partition_point(|k| k.last < lsn))
    }

    /// Has the records after the ones it was sent read from the disk, up to `to`.
    fn read(&self, l: &mut Link, to: u64, crc: u32) {
        let (cancelled, shelf, room) = Default::default();
        let job = Arc::new(Job { from: l.sent + 1, to, crc, cancelled, shelf, room });
        self.jobs.send(job.clone()).expect("the catch-up thread");
        l.job = Some(Reading(job));
    }

    fn serve(&mut self, l: &mut Link, now: u64, readable: bool) -> Result<bool, NoLink> {
        let (before, mut pinged, mut reads) = (l.acked, 0, 0);
        if readable || l.s.holds() {
            (pinged, reads) = l.hear()?;
        }
        if !self.lends || l.acked < l.before {
            l.asked = 0;
        } else if reads != 0 {
            self.lent_until = self.lent_until.max(boot_ns().saturating_add(reads));
        }
        if pinged != 0 {
            l.ping_acked = pinged;
            self.lease_until = self.lease_until.max(pinged + LEASE_HERE);
        }
        if PAUSED.load(Relaxed) {
            self.acked = self.acked.max(l.acked);
            l.progress = now;
            return Ok(readable);
        }
        // Only what the standby owes counts, not how long this node's disk or its rate take: an acknowledgement for each
        // frame it began to get, and an answer to each ping.
        if l.acked > before || (l.acked >= l.owed && (pinged != 0 || l.ping_acked >= l.ping_sent)) {
            l.progress = now;
        } else if self.overdue(l.progress, now) {
            return Err(NoLink::Silent { since: l.progress, what: "stopped acking" });
        }
        let sent = self.send(l, now)?;
        self.acked = self.acked.max(l.acked);
        while self.kept.front().is_some_and(|k| k.last <= l.acked) {
            self.drop_first();
        }
        Ok(readable || sent)
    }

    fn send(&mut self, l: &mut Link, now: u64) -> Result<bool, NoLink> {
        let mut turn = 0;
        let mut full = false;
        l.paced = false;
        while turn < TURN {
            if l.out.is_none() {
                l.out = self.next_frame(l, now)?;
            }
            let Some(o) = &mut l.out else { break };
            let mut rest = &o.frame[o.off..];
            if o.from_disk {
                let most = self.pace.refill(now);
                rest = &rest[..rest.len().min(usize::try_from(most).unwrap_or(usize::MAX))];
                if rest.is_empty() {
                    (l.paced, l.progress) = (true, now);
                    break;
                }
            }
            match l.s.write(rest) {
                Ok(n) => {
                    (o.off, turn) = (o.off + n, turn + n);
                    l.owed = l.owed.max(o.last);
                    self.shipped.all += n as u64;
                    self.shipped.from_disk += if o.from_disk { n as u64 } else { 0 };
                    if o.from_disk && self.pace.rate != 0 {
                        self.pace.tokens -= n as u64;
                    }
                    if o.off == o.frame.len() {
                        l.out = None;
                    }
                }
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) if waits(&e) => {
                    full = true;
                    break;
                }
                Err(_) => return Err(NoLink::Gone),
            }
        }
        if let Err(e) = l.s.flush() {
            if !waits(&e) {
                return Err(NoLink::Gone);
            }
            full = true;
        }
        let want = EPOLLIN | if full { EPOLLOUT } else { 0 };
        if want != l.watched {
            self.epoll.modify(l.s.as_raw_fd(), want, 1).map_err(|_| NoLink::Gone)?;
            l.watched = want;
        }
        Ok(turn != 0)
    }

    /// A ping goes before records, and records from the disk before those in memory.
    fn next_frame(&self, l: &mut Link, now: u64) -> Result<Option<Out>, NoLink> {
        let out = |frame, last, from_disk| Ok(Some(Out { frame, off: 0, last, from_disk }));
        if now >= l.ping_at {
            (l.ping_sent, l.ping_at) = (now, now + PING_EVERY);
            return out(Arc::new(header(0, PING, now, 0)), 0, false);
        }
        if let Some(here) = self.proof.filter(|_| !l.told) {
            l.told = true;
            return out(Arc::new(header(0, PROVEN, here, self.about.term)), 0, false);
        }
        if l.asked != 0 {
            return out(Arc::new(header(0, LENT, take(&mut l.asked), 0)), 0, false);
        }
        if let Some(r) = &l.job {
            match r.0.next() {
                None => return Ok(None),
                Some(Ok((last, frame))) => {
                    l.verified(); // the reader looked before its first frame
                    l.sent = last;
                    return out(Arc::new(frame), last, true);
                }
                Some(Err(End::Other)) => return Err(NoLink::Diverged(None)),
                Some(Err(End::Gone)) => return Err(NoLink::Reclaimed),
                Some(Err(End::Whole)) => {
                    l.verified();
                    l.job = None;
                }
            }
        }
        if l.sent + 1 >= self.next {
            return Ok(None);
        }
        if self.first() > l.sent + 1 {
            self.read(l, self.first(), 0);
            return Ok(None);
        }
        let k = self.holding(l.sent + 1).expect("kept records have no gap");
        let mut frame = k.frame.clone();
        if k.first <= l.sent {
            let at = records(&frame).find(|r| r.0 == l.sent + 1).expect("a record of it").1;
            frame = Arc::new(stamped([&[0; HEADER][..], &frame[at..]].concat(), l.sent + 1, k.last));
        }
        l.sent = k.last;
        out(frame, k.last, false)
    }
}

#[cfg(test)]
mod answers;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rate_is_kept_however_often_it_is_asked() {
        for (rate, step) in [(1 << 20, 1000), (1 << 20, 7), (3 << 20, 999_983), (100, 1_000_000)] {
            let (mut p, start) = (Pace { rate, ..Pace::default() }, 5_000_000);
            let (mut now, mut sent) = (start, 0);
            assert_eq!(p.refill(now), 0);
            for _ in 0..100_000 {
                now += step;
                let n = p.refill(now);
                (p.tokens, sent) = (p.tokens - n, sent + n);
            }
            let want = (u128::from(now - start) * u128::from(rate) / 1_000_000_000) as u64;
            assert!(sent.abs_diff(want) <= 1 + want / 1000, "{rate} {step}: {sent} of {want}");
            // Time in which nothing was sent is not made up for.
            assert_eq!(p.refill(now + 100_000 * MS * 1000), (rate / 100).max(64 << 10));
        }
        assert_eq!(Pace::default().refill(1), u64::MAX);
    }
}
