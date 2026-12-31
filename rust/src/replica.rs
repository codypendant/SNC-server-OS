//! The standby's end of a replication link (docs/REPLICATION.md; src/core/replication.cpp, Receiver). It takes the
//! stream one atomic group at a time and reads no more while its own log is full (S4-2, docs/RUST_STAGE4_DESIGN.md).

use std::io::{self, ErrorKind, Read, Write};
use std::mem::take;
use std::net::{Ipv4Addr, SocketAddr, TcpListener};
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Acquire;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::conn::Waker;
use crate::id::le64;
use crate::node::{write_authority, write_history};
use crate::promote::Order;
use crate::sender::LEASE as LEASE_NS;
use crate::shard::Shard;
use crate::sys::{EPOLLIN, EPOLLOUT, Epoll, boot_ns, set_backlog};
use crate::tls::{self, Chan, Shaking, Stream, refused, victim};
use crate::wal::{MAX_PAYLOAD, RECORD_HEADER, claimed, fatal, record_size, strerror};

pub(crate) const MAGIC: &[u8; 8] = b"SNCREPL6";
pub(crate) const HELLO: usize = 64;
pub(crate) const HEADER: usize = 24;

/// Kinds of frame.
pub(crate) const RECORDS: u32 = 0;
pub(crate) const LEASE: u32 = 1;
pub(crate) const PING: u32 = 2;
pub(crate) const PROVEN: u32 = 3;

/// Why a Hello is refused.
const SPACE: u32 = 1;
pub(crate) const TERM: u32 = 3;
pub(crate) const HISTORY: u32 = 4;
pub(crate) const AUTHORITY: u32 = 5;

/// Connections that have not said a whole Hello, and how long each may take (AFR-R-42).
const PENDING: usize = 4;
const HELLO_TIME: Duration = Duration::from_secs(1);
/// Records of the largest atomic group. An engine that comes to write larger ones must raise this in both engines first.
const GROUP: usize = 4;
const BUFFER: usize = HEADER + GROUP * record_size(MAX_PAYLOAD);
/// Read in one turn of the shard.
const TURN: usize = 1 << 20;
const ACCEPT_REST: Duration = Duration::from_millis(100);

/// What the shards of a space on disk share: the line of WAL it continues, the lease authority it names.
pub(crate) struct Line {
    pub dir: PathBuf,
    pub authority: u64,
    pub known: Mutex<Known>,
    /// To whoever may write the superblock.
    pub orders: Sender<Order>,
}

pub(crate) struct Known {
    /// None: a standby that holds nothing yet, and takes its first primary's.
    pub history: Option<[u8; 16]>,
    /// Another node has named the same authority.
    pub verified: bool,
}

/// Who a shard is to the other node's.
#[derive(Clone)]
pub(crate) struct About {
    pub uuid: [u8; 16],
    pub shard: u16,
    pub shards: u16,
    pub slot_crc: u32,
    pub term: u64,
    pub line: Arc<Line>,
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct LinkStats {
    pub live: bool,
    /// A primary of this term has shown that this shard holds all that it has.
    pub proven: bool,
    pub records: u64,
    pub connects: u64,
}

pub(crate) struct Receiver {
    about: About,
    listener: TcpListener,
    /// Set while the listener is out of the poll, after an accept failed for want of descriptors or memory.
    resting: Option<Instant>,
    epoll: Epoll,
    /// Rings when a handshake ended.
    bell: Waker,
    pending: Vec<Pending>,
    link: Option<Link>,
    buf: Vec<u8>,
    stats: LinkStats,
    /// How long it asks to serve reads each time; 0: it does not.
    reads: u64,
    /// The newest term that was asked for.
    newer: u64,
    /// It follows no primary any more, and stays to tell the old one.
    fencing: bool,
    /// Until when it lets its primary serve.
    granted: u64,
}

struct Pending {
    s: Result<Stream, Shaking>,
    from: Ipv4Addr,
    /// The name in its certificate, else its address.
    who: String,
    end: Instant,
    hello: [u8; HELLO],
    len: usize,
}

struct Link {
    s: Stream,
    /// The bytes of the buffer that are not taken yet.
    start: usize,
    end: usize,
    /// Of the frame of records under way, the bytes to come.
    left: usize,
    greeted: bool,
    owed: Owed,
    /// How long it asks to serve reads each time, and until when it may.
    reads: u64,
    may_read: u64,
    watched: u32,
}

/// What a standby owes its primary.
#[derive(Default)]
struct Owed {
    /// On its way, and never more than one answer: while the primary does not read, the later ones become one.
    out: Vec<u8>,
    acked: u64,
    /// The time in a ping that is not answered yet.
    ping: u64,
    /// When it last asked to serve reads.
    asked: u64,
}

impl Owed {
    /// When it asks again to serve reads for `reads`.
    fn asks(&self, reads: u64) -> u64 {
        self.asked + reads / 4
    }

    /// `durable`: the last record that this disk holds. `reads`: how long it asks to serve reads each time; 0: it does not.
    fn send(&mut self, durable: u64, reads: u64, mut to: impl Write) -> io::Result<()> {
        loop {
            if self.out.is_empty() {
                let now = if reads == 0 { 0 } else { boot_ns() };
                let asks = reads != 0 && now >= self.asks(reads);
                if durable <= self.acked && self.ping == 0 && !asks {
                    return Ok(());
                }
                self.asked = now;
                self.acked = self.acked.max(durable);
                self.out =
                    [self.acked, now, reads, take(&mut self.ping)].iter().flat_map(|v| v.to_le_bytes()).collect();
            }
            match to.write(&self.out) {
                Ok(n) => drop(self.out.drain(..n)),
                Err(e) if waits(&e) => return Ok(()),
                Err(e) => return Err(e),
            }
        }
    }
}

/// Why a link ends. None: it is gone.
type Ended = Option<String>;

enum Verdict {
    Admit,
    Refuse(u32),
    /// Once this node has the primary's term.
    Later,
    Close,
}

pub(crate) fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

pub(crate) fn waits(e: &io::Error) -> bool {
    matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted)
}

impl Line {
    pub fn new(dir: &Path, authority: u64, history: Option<[u8; 16]>, verified: bool, orders: Sender<Order>) -> Line {
        let known = Mutex::new(Known { history, verified });
        Line { dir: dir.to_owned(), authority, known, orders }
    }

    /// Another node has named the same authority: that is on disk before this returns.
    pub fn verify(&self) {
        let mut known = self.known.lock().unwrap();
        if !known.verified {
            write_authority(&self.dir, self.authority).unwrap_or_else(|e| fatal("the lease_authority file", e));
            eprintln!("snc: lease authority verified with a peer");
            known.verified = true;
        }
    }
}

impl About {
    fn say(&self, what: std::fmt::Arguments) {
        eprintln!("snc: standby shard {}: {what}", self.shard);
    }

    fn same_authority(&self, id: u64) -> bool {
        let here = self.line.authority;
        if id == 0 || id != here {
            self.say(format_args!("the primary names another lease authority ({id:016x}, here {here:016x})"));
            return false;
        }
        true
    }

    fn same_history(&self, id: [u8; 16]) -> bool {
        let mut known = self.line.known.lock().unwrap();
        if known.history.is_none() {
            write_history(&self.line.dir, &(id, Vec::new())).unwrap_or_else(|e| fatal("the history file", e));
            eprintln!("snc: standby with no WAL adopted its primary's history");
        }
        if *known.history.get_or_insert(id) != id {
            self.say(format_args!("the primary is on another history (AFR-R-33): reseed this standby"));
            return false;
        }
        true
    }

    fn judge(&self, h: &[u8; HELLO], newer: &mut u64, fencing: bool, shard: &Shard) -> Verdict {
        let u16_at = |at: usize| u16::from_le_bytes([h[at], h[at + 1]]);
        let same = h[8..24] == self.uuid
            && u16_at(24) == self.shard
            && u16_at(26) == self.shards
            && u32_at(h, 28) == self.slot_crc;
        let term = le64(&h[32..]);
        if !same {
            return Verdict::Refuse(SPACE);
        }
        if term < self.term {
            return Verdict::Refuse(TERM);
        }
        if term == u64::MAX {
            self.say(format_args!("the primary's term is not a valid one"));
            return Verdict::Refuse(SPACE);
        }
        if fencing {
            return Verdict::Refuse(SPACE);
        }
        if !self.same_authority(le64(&h[56..])) {
            return Verdict::Refuse(AUTHORITY);
        }
        if !self.same_history(h[40..56].try_into().unwrap()) {
            return Verdict::Refuse(HISTORY);
        }
        if term > shard.progress().term.load(Acquire) {
            if *newer != term {
                *newer = term;
                let _ = self.line.orders.send(Order::Adopt(term)); // nobody is there once it stops
            }
            return Verdict::Later;
        }
        self.line.verify();
        Verdict::Admit
    }

    fn answer(&self, status: u32, (next, crc): (u64, u32)) -> Vec<u8> {
        [&MAGIC[..], &status.to_le_bytes(), &crc.to_le_bytes(), &next.to_le_bytes(), &self.line.authority.to_le_bytes()]
            .concat()
    }
}

/// The size of the atomic group at the start of `b`, in a frame with `left` bytes of records to come, and how many
/// records it has. None: it is not all here.
fn group(b: &[u8], left: usize) -> Result<Option<(usize, u64)>, Ended> {
    let mut at = 0;
    for n in 1..=GROUP {
        let Some(h) = b.get(at..at + RECORD_HEADER) else {
            return if left - at < RECORD_HEADER { Err(bad()) } else { Ok(None) };
        };
        let (size, more) = claimed(h).filter(|(size, _)| *size <= left - at).ok_or_else(bad)?;
        at += size;
        if !more {
            return Ok((at <= b.len()).then_some((at, n as u64)));
        }
    }
    Err(Some(format!("an atomic group of more than {GROUP} records")))
}

fn bad() -> Ended {
    Some("bad record from primary".into())
}

impl Link {
    fn new(s: Stream, reads: u64) -> Link {
        Link {
            s,
            start: 0,
            end: 0,
            left: 0,
            greeted: false,
            owed: Owed::default(),
            reads,
            may_read: 0,
            watched: EPOLLIN,
        }
    }

    /// Takes the control frames and the whole groups that are here, while the log has room.
    fn take(
        &mut self,
        buf: &[u8],
        shard: &mut Shard,
        term: u64,
        stats: &mut LinkStats,
        granted: &mut u64,
    ) -> Result<bool, Ended> {
        let mut did = false;
        loop {
            let b = &buf[self.start..self.end];
            if self.left == 0 {
                let Some(h) = b.get(..HEADER) else { return Ok(did) };
                let (len, first, last) = (u32_at(h, 0), le64(&h[8..]), le64(&h[16..]));
                match u32_at(h, 4) {
                    RECORDS => self.left = len as usize,
                    PING if len == 0 => {
                        *granted = boot_ns() + LEASE_NS;
                        self.owed.ping = self.owed.ping.max(first);
                    }
                    PROVEN if len == 0 => stats.proven |= last == term && first <= shard.durable_lsn(),
                    // It counts from when this node asked. The two clocks may run a little apart.
                    LEASE if len == 0 => self.may_read = self.may_read.max(first.saturating_add(self.reads / 10 * 9)),
                    _ => return Err(Some("a frame of an unknown kind from the primary".into())),
                }
                self.start += HEADER;
            } else {
                if shard.log_full() {
                    return Ok(did);
                }
                let Some((size, n)) = group(b, self.left)? else { return Ok(did) };
                shard.install(&b[..size]).map_err(Some)?;
                stats.records += n;
                self.start += size;
                self.left -= size;
            }
            did = true;
        }
    }

    fn serve(
        &mut self,
        buf: &mut [u8],
        shard: &mut Shard,
        about: &About,
        stats: &mut LinkStats,
        granted: &mut u64,
        epoll: &Epoll,
    ) -> Result<bool, Ended> {
        let (next, _) = shard.log_end();
        if !self.greeted && shard.durable_lsn() + 1 >= next {
            // The primary counts what the answer names as acknowledged, so all of it is durable.
            self.owed = Owed { out: about.answer(0, shard.log_end()), acked: next - 1, ping: 0, asked: 0 };
            self.greeted = true;
        }
        let mut did = false;
        let mut turn = 0;
        while self.greeted {
            did |= self.take(buf, shard, about.term, stats, granted)?;
            if shard.log_full() || turn >= TURN {
                break;
            }
            if self.start == self.end {
                (self.start, self.end) = (0, 0);
            } else if self.end == buf.len() {
                buf.copy_within(self.start..self.end, 0);
                (self.start, self.end) = (0, self.end - self.start);
            }
            match self.s.read(&mut buf[self.end..]) {
                Ok(0) => return Err(None),
                Ok(n) => (self.end, turn) = (self.end + n, turn + n),
                Err(e) if waits(&e) => break,
                Err(_) => return Err(None),
            }
        }
        if self.greeted {
            self.owed.send(shard.durable_lsn(), self.reads, &mut self.s).map_err(|_| None)?;
        }
        if let Err(e) = self.s.flush()
            && !waits(&e)
        {
            return Err(None);
        }
        // The poll is level-triggered, so what will not be read must leave it.
        let read = if self.greeted && !shard.log_full() { EPOLLIN } else { 0 };
        let want = read | if self.owed.out.is_empty() && !self.s.owes() { 0 } else { EPOLLOUT };
        if want != self.watched {
            epoll.modify(self.s.as_raw_fd(), want, 0).map_err(|_| None)?;
            self.watched = want;
        }
        Ok(did)
    }
}

impl Receiver {
    pub fn new(listener: TcpListener, about: About, reads: u64) -> io::Result<Receiver> {
        listener.set_nonblocking(true)?;
        set_backlog(&listener, PENDING as i32)?;
        let epoll = Epoll::new()?;
        epoll.add(listener.as_raw_fd(), EPOLLIN, 0)?;
        let bell = Waker::new()?;
        epoll.add(bell.fd(), EPOLLIN, 0)?;
        Ok(Receiver {
            about,
            listener,
            resting: None,
            epoll,
            bell,
            pending: Vec::new(),
            link: None,
            buf: vec![0; BUFFER],
            stats: LinkStats::default(),
            reads,
            newer: 0,
            fencing: false,
            granted: boot_ns() + LEASE_NS,
        })
    }

    /// Leaves its primary: no term but this one, or a newer one, is that of a primary now.
    pub fn adopt(&mut self, term: u64) {
        self.link = None;
        self.about.term = term;
        self.stats.proven = false;
    }

    /// `adopt`, and from now on it follows nobody.
    pub fn fence(&mut self, term: u64) {
        self.adopt(term);
        self.fencing = true;
    }

    pub fn reads(&self) -> bool {
        self.reads != 0
    }

    /// Its primary acknowledges nothing now that this node lacks.
    pub fn may_read(&self) -> bool {
        self.link.as_ref().is_some_and(|l| boot_ns() < l.may_read)
    }

    pub fn granted(&self) -> u64 {
        self.granted
    }

    pub fn stats(&self) -> LinkStats {
        LinkStats { live: self.link.is_some(), ..self.stats }
    }

    /// Readable once there is something to do here.
    pub fn epoll(&self) -> &Epoll {
        &self.epoll
    }

    /// How long nothing happens here by itself.
    pub fn quiet(&self) -> Option<Duration> {
        let ends = self.pending.iter().map(|p| p.end).chain(self.resting.map(|t| t + ACCEPT_REST));
        let end = ends.min().map(|t| t.saturating_duration_since(Instant::now()));
        let ask = self.link.as_ref().filter(|l| l.reads != 0 && l.greeted && l.owed.out.is_empty());
        let ask = ask.map(|l| Duration::from_nanos(l.owed.asks(l.reads).saturating_sub(boot_ns())));
        end.into_iter().chain(ask).min()
    }

    /// Takes in what arrived and answers. Whether there was anything to do.
    pub fn poll(&mut self, shard: &mut Shard) -> bool {
        if self.resting.is_some_and(|t| t.elapsed() >= ACCEPT_REST) {
            self.resting = None;
            self.epoll.add(self.listener.as_raw_fd(), EPOLLIN, 0).expect("epoll_ctl");
        }
        let ready = !self.epoll.wait(Some(Duration::ZERO)).expect("epoll_wait").is_empty();
        if ready && tls::on() {
            self.bell.clear();
        }
        let mut did = self.hellos(shard);
        if ready && self.resting.is_none() {
            did |= self.accept(shard);
        }
        let Some(l) = &mut self.link else { return did };
        // Not watched, it may have been held back.
        let rests = l.greeted && (l.reads == 0 || boot_ns() < l.owed.asks(l.reads));
        if !ready
            && rests
            && l.watched == EPOLLIN
            && l.start == l.end
            && !l.s.holds()
            && shard.durable_lsn() == l.owed.acked
        {
            return did;
        }
        match l.serve(&mut self.buf, shard, &self.about, &mut self.stats, &mut self.granted, &self.epoll) {
            Ok(more) => did | more,
            Err(why) => {
                if let Some(why) = why {
                    self.about.say(format_args!("{why}, dropping link"));
                }
                self.link = None;
                true
            }
        }
    }

    fn accept(&mut self, shard: &Shard) -> bool {
        let mut did = false;
        loop {
            match self.listener.accept() {
                Ok((s, SocketAddr::V4(from))) => {
                    let from = *from.ip();
                    if self.pending.len() == PENDING {
                        let heard = |p: &Pending| p.s.as_ref().map_or_else(Shaking::heard, |_| tls::on() || p.len > 0);
                        let all: Vec<_> = self.pending.iter().map(|p| (p.from, heard(p))).collect();
                        self.pending.remove(victim(&all, from));
                    }
                    if s.set_nonblocking(true).and_then(|_| s.set_nodelay(true)).is_err() {
                        continue;
                    }
                    let s = if tls::on() {
                        Ok(Err(Shaking::new(s, Chan::Repl, tls::MEMBER, &self.bell)))
                    } else {
                        self.epoll.add(s.as_raw_fd(), EPOLLIN, 0).map(|_| Ok(s.into())).map_err(|e| strerror(&e))
                    };
                    let end = Instant::now() + HELLO_TIME;
                    match s {
                        Ok(s) => {
                            let who = from.to_string();
                            self.pending.push(Pending { s, from, who, end, hello: [0; HELLO], len: 0 });
                            did |= self.hellos(shard);
                        }
                        Err(why) => refused("replication", from, &why, false),
                    }
                }
                Ok(_) => {}
                Err(e) if e.kind() == ErrorKind::WouldBlock => return did,
                Err(e) if matches!(e.kind(), ErrorKind::ConnectionAborted | ErrorKind::Interrupted) => {}
                Err(_) => {
                    self.epoll.delete(self.listener.as_raw_fd()).expect("epoll_ctl");
                    self.resting = Some(Instant::now());
                    return did;
                }
            }
        }
    }

    /// A connection becomes the link only once its Hello is admitted; until then the link there is stays as it was.
    fn hellos(&mut self, shard: &Shard) -> bool {
        let mut did = false;
        let mut i = 0;
        while let Some(p) = self.pending.get_mut(i) {
            let s = match &mut p.s {
                Ok(s) => s,
                Err(shaking) => {
                    let late = Instant::now() >= p.end;
                    let why = match shaking.ended() {
                        None if !late => {
                            i += 1;
                            continue;
                        }
                        None => "handshake deadline".into(),
                        Some(Err(why)) => why,
                        Some(Ok((s, peer))) => match self.epoll.add(s.as_raw_fd(), EPOLLIN, 0) {
                            Ok(()) => {
                                (p.s, p.who) = (Ok(s), peer.name);
                                continue;
                            }
                            Err(e) => strerror(&e),
                        },
                    };
                    refused("replication", p.from, &why, false);
                    self.pending.remove(i);
                    continue;
                }
            };
            let gone = match s.read(&mut p.hello[p.len..]) {
                Ok(_) if p.len == HELLO => false,
                Ok(n) => {
                    p.len += n;
                    n == 0
                }
                Err(e) => !waits(&e),
            };
            // Another version's Hello may be shorter than ours.
            let foreign = p.len >= 8 && &p.hello[..8] != MAGIC;
            if !gone && !foreign && p.len < HELLO && Instant::now() < p.end {
                i += 1;
                continue;
            }
            let verdict = if foreign && !gone {
                self.about.say(format_args!("refused another replication version: a mixed pair does not run"));
                Verdict::Refuse(SPACE)
            } else if p.len < HELLO || gone {
                Verdict::Close
            } else {
                self.about.judge(&p.hello, &mut self.newer, self.fencing, shard)
            };
            if matches!(verdict, Verdict::Later) && Instant::now() < p.end {
                i += 1;
                continue;
            }
            did = true;
            let p = self.pending.remove(i);
            let Ok(mut s) = p.s else { unreachable!("it said Hello") };
            match verdict {
                Verdict::Admit => {
                    self.about.say(format_args!("replication link from {}", p.who));
                    self.link = Some(Link::new(s, self.reads));
                    self.stats.connects += 1;
                }
                Verdict::Refuse(why) => {
                    let end = if self.fencing { (0, 0) } else { shard.log_end() };
                    let _ = s.write(&self.about.answer(why, end));
                }
                Verdict::Later | Verdict::Close => {}
            }
        }
        did
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ObjectId;
    use crate::wal::{RecType, Record, encode};

    const HOSTS: [Ipv4Addr; 3] = [Ipv4Addr::new(10, 0, 0, 1), Ipv4Addr::new(10, 0, 0, 2), Ipv4Addr::new(10, 0, 0, 3)];

    #[test]
    fn a_full_set_loses_the_oldest_silent_one_of_the_busiest_host() {
        let [a, b, c] = HOSTS;
        for (pending, new, goes) in [
            ([(a, false), (a, false), (a, false), (a, false)], a, 0),
            ([(a, true), (a, false), (a, true), (a, false)], a, 1),
            ([(a, true), (a, true), (a, true), (a, true)], a, 0),
            ([(b, false), (a, false), (a, false), (a, false)], a, 1),
            ([(b, false), (a, false), (a, false), (a, false)], b, 1),
            ([(b, false), (a, true), (b, false), (a, false)], c, 0),
            ([(b, false), (a, true), (b, false), (a, false)], a, 3),
        ] {
            assert_eq!(victim(&pending, new), goes, "{pending:?} {new}");
        }
    }

    /// A connection that takes this many bytes more.
    struct Room(usize, Vec<u8>);

    impl Write for &mut Room {
        fn write(&mut self, b: &[u8]) -> io::Result<usize> {
            let n = b.len().min(self.0).min(5);
            if n == 0 {
                return Err(ErrorKind::WouldBlock.into());
            }
            self.0 -= n;
            self.1.extend(&b[..n]);
            Ok(n)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn while_the_primary_does_not_read_the_answers_become_one() {
        for room in 0..100 {
            let mut to = Room(room, Vec::new());
            let mut owed = Owed { out: vec![9; 32], acked: 4, ping: 0, asked: 0 };
            for i in 1..=1000 {
                owed.ping = 100 + i;
                owed.send(4 + i / 2, 0, &mut to).unwrap();
                assert!(owed.out.len() <= 32, "{i} answers later {} bytes wait", owed.out.len());
            }
            to.0 = usize::MAX;
            owed.send(504, 0, &mut to).unwrap();
            let (first, all) = to.1.split_at(32);
            assert_eq!((first, all.len() % 32, owed.out.len()), (&[9; 32][..], 0, 0));
            let answers: Vec<_> = all.chunks(32).map(|a| (le64(a), le64(&a[24..]))).collect();
            assert!(answers.is_sorted() && answers.len() <= room / 32 + 2, "{answers:?}");
            assert_eq!(answers.last(), Some(&(504, 1100)));
        }
    }

    fn records(groups: &[&[usize]]) -> Vec<u8> {
        let mut all = Vec::new();
        for g in groups {
            for (i, &n) in g.iter().enumerate() {
                let payload = vec![7; n];
                let (id, group_next) = (ObjectId::new(1, 1), i + 1 < g.len());
                let r = Record {
                    lsn: 1,
                    rec_type: RecType::Update,
                    type_id: 1,
                    id,
                    version: 1,
                    schema_ver: 1,
                    group_next,
                    payload: &payload,
                };
                let mut b = vec![0; record_size(n)];
                encode(&r, &mut b);
                all.extend(b);
            }
        }
        all
    }

    /// At every length that can have arrived.
    #[test]
    fn a_group_is_taken_whole_or_not_at_all() {
        for g in [&[0][..], &[5, 8], &[1, 2, 3], &[9, 9, 9, 9]] {
            let all = records(&[g, &[3]]);
            let size = records(&[g]).len();
            for n in 0..=all.len() {
                let whole = (n >= size).then_some((size, g.len() as u64));
                assert_eq!(group(&all[..n], all.len()), Ok(whole), "{g:?} {n}");
            }
        }
    }

    #[test]
    fn a_claim_past_the_format_or_the_frame_ends_the_link() {
        let whole = records(&[&[1, 1, 1, 1, 1]]);
        assert!(group(&whole, whole.len()).unwrap_err().unwrap().contains("more than 4 records"));
        let two = records(&[&[8, 8]]);
        for left in [RECORD_HEADER - 1, two.len() / 2 - 8, two.len() / 2, two.len() - 8] {
            assert_eq!(group(&two[..left], left), Err(bad()), "a frame of {left} bytes");
        }
        let mut huge = records(&[&[0]]);
        for n in [MAX_PAYLOAD as u32, MAX_PAYLOAD as u32 + 1, u32::MAX] {
            huge[52..56].copy_from_slice(&n.to_le_bytes());
            huge[4..8].copy_from_slice(&(record_size(n as usize) as u32).to_le_bytes());
            let want = if n as usize > MAX_PAYLOAD { Err(bad()) } else { Ok(None) };
            assert_eq!(group(&huge, u32::MAX as usize), want, "{n}");
        }
    }
}
