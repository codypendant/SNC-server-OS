//! A listening socket and its connections on one thread, never blocking on a client (docs/AFR_R41_R45_DUET_FINDINGS.md
//! F3, F5a; src/net/conn_set.cpp). A client that does not read what it asked for gets no more of its requests run past
//! `OUT_SOFT` of unread answers, and is closed past `OUT_HARD`. One that shuts its side still gets every answer.

use std::fs::File;
use std::io::{self, ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpListener};
use std::os::fd::AsRawFd;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::sys::{EPOLLERR, EPOLLHUP, EPOLLIN, EPOLLOUT, Epoll, event, set_backlog};
use crate::tls::{self, Acceptor, Chan, Stream};

pub const OUT_SOFT: usize = 1 << 20;
pub const OUT_HARD: usize = 8 << 20;
pub const HEADER: usize = 48;
const MAX_FRAME: usize = HEADER + (64 << 10);
const READ_CHUNK: usize = 64 << 10;
const BACKLOG: i32 = 1024;
/// Accepts per poll, so a flood of connections leaves the shard its other work.
const ACCEPTS: usize = 16;
/// How long the listener rests after an accept failed for want of descriptors or memory.
const ACCEPT_REST: Duration = Duration::from_millis(100);
const LISTENER: u64 = u64::MAX;
const WAKE: u64 = u64::MAX - 1;
const WATCHED: u64 = u64::MAX - 2;
const SHAKEN: u64 = u64::MAX - 3;

/// One connection, for an answer that comes later. It names nothing once the connection is closed. In the order in
/// which these `Conns` took them.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct ConnId(pub u64);

/// Of a `ConnId`: the slot, below the connection's number.
const SLOT_BITS: u32 = 24;

impl ConnId {
    fn new(slot: usize, number: u64) -> ConnId {
        assert!(slot < 1 << SLOT_BITS && number < (1 << (64 - SLOT_BITS)) - 1); // none of those above
        ConnId(number << SLOT_BITS | slot as u64)
    }

    fn slot(self) -> usize {
        (self.0 & ((1 << SLOT_BITS) - 1)) as usize
    }
}

struct Conn {
    s: Stream,
    id: ConnId,
    /// Received and not yet run.
    input: Vec<u8>,
    out: Vec<u8>,
    sent: usize,
    /// Answers `respond` still has to bring.
    owed: usize,
    events: u32,
    dirty: bool,
    /// The socket is full.
    blocked: bool,
    eof: bool,
}

impl Conn {
    fn unread(&self) -> usize {
        self.out.len() - self.sent
    }
}

/// Runs what clients send.
pub trait Handler {
    /// Bytes that arrived, with whole frames first, before the frames are run one by one.
    fn ahead(&self, _input: &[u8]) {}

    fn run(&mut self, from: ConnId, frame: &[u8], out: &mut Vec<u8>) -> Ran;
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ran {
    /// The answer is appended.
    Answered,
    /// `Conns::respond` will bring it.
    Later,
    /// The connection is closed, without an answer.
    Close,
}

/// The whole frames at the start of `input`.
#[derive(Clone)]
pub struct Frames<'a>(pub &'a [u8]);

impl<'a> Iterator for Frames<'a> {
    type Item = &'a [u8];

    fn next(&mut self) -> Option<&'a [u8]> {
        let len = u32::from_le_bytes(self.0.get(..4)?.try_into().unwrap()) as usize;
        let (f, rest) = self.0.split_at_checked(len).filter(|_| len >= HEADER)?;
        self.0 = rest;
        Some(f)
    }
}

/// Ends the wait of `Conns::poll` from another thread.
#[derive(Clone)]
pub struct Waker(Arc<File>);

impl Waker {
    pub fn new() -> io::Result<Waker> {
        Ok(Waker(Arc::new(event()?)))
    }

    pub fn wake(&self) {
        let _ = (&*self.0).write(&1u64.to_ne_bytes());
    }

    /// Readable once it was woken, until `clear`.
    pub(crate) fn fd(&self) -> i32 {
        self.0.as_raw_fd()
    }

    pub(crate) fn clear(&self) {
        let _ = (&*self.0).read(&mut [0; 8]);
    }
}

/// The system call that failed, as snc_server names it, and why.
pub type Failed = (&'static str, io::Error);
const CTL: fn(io::Error) -> Failed = |e| ("epoll_ctl", e);

pub struct Conns {
    /// None: it takes no connection.
    listener: Option<TcpListener>,
    waker: Waker,
    /// Set while the listener is out of the poll.
    resting: Option<Instant>,
    /// Where handshakes end, with TLS.
    shaking: Option<Acceptor>,
    epoll: Epoll,
    slots: Vec<Option<Conn>>,
    free: Vec<usize>,
    /// How many were taken.
    taken: u64,
    dirty: Vec<ConnId>,
    scratch: Vec<u8>,
    /// No new request is taken.
    closing: bool,
}

impl Conns {
    pub fn new(listener: impl Into<Option<TcpListener>>, waker: Waker) -> Result<Conns, Failed> {
        let listener = listener.into();
        let epoll = Epoll::new().map_err(|e| ("epoll_create1", e))?;
        if let Some(l) = &listener {
            l.set_nonblocking(true).map_err(|e| ("fcntl", e))?;
            set_backlog(l, BACKLOG).map_err(|e| ("listen", e))?;
            epoll.add(l.as_raw_fd(), EPOLLIN, LISTENER).map_err(CTL)?;
        }
        epoll.add(waker.0.as_raw_fd(), EPOLLIN, WAKE).map_err(CTL)?;
        let shaking = tls::on().then(|| Acceptor::new("client", Chan::Client, tls::CLIENT | tls::OPERATOR));
        let shaking = shaking.transpose().map_err(|e| ("eventfd", e))?;
        if let Some(a) = &shaking {
            epoll.add(a.fd(), EPOLLIN, SHAKEN).map_err(CTL)?;
        }
        Ok(Conns {
            listener,
            waker,
            resting: None,
            shaking,
            epoll,
            slots: Vec::new(),
            free: Vec::new(),
            taken: 0,
            dirty: Vec::new(),
            scratch: vec![0; READ_CHUNK],
            closing: false,
        })
    }

    /// Ends the wait of `poll` while this descriptor is readable.
    pub fn watch(&self, fd: i32) -> Result<(), Failed> {
        self.epoll.add(fd, EPOLLIN, WATCHED).map_err(CTL)
    }

    /// From now on only sends answers.
    pub fn close_to_requests(&mut self) {
        self.closing = true;
    }

    /// Accepts, reads and runs whole frames, waiting up to `wait` for something to do (None: until there is). `run`
    /// gets each frame. False if nothing was ready.
    pub fn poll(&mut self, wait: Option<Duration>, run: &mut impl Handler) -> Result<bool, Failed> {
        if self.resting.is_some_and(|t| t.elapsed() >= ACCEPT_REST) {
            self.listen_again()?;
        }
        let wait = if self.resting.is_some() { Some(wait.map_or(ACCEPT_REST, |w| w.min(ACCEPT_REST))) } else { wait };
        let events = self.epoll.wait(wait).map_err(|e| ("epoll_wait", e))?;
        for &(token, ready) in &events {
            if token == LISTENER {
                if !self.closing {
                    self.accept()?;
                }
                continue;
            }
            if token == WAKE {
                let _ = (&*self.waker.0).read(&mut [0; 8]);
                continue;
            }
            if token == WATCHED {
                continue;
            }
            if token == SHAKEN {
                while let Some(one) = self.shaking.as_mut().and_then(Acceptor::take) {
                    self.add(one.s)?;
                }
                continue;
            }
            let id = ConnId(token);
            if self.get(id).is_none() {
                continue; // closed by an earlier event of this poll
            }
            if ready & (EPOLLERR | EPOLLHUP) != 0 {
                self.close(id);
                continue;
            }
            if ready & EPOLLOUT != 0 {
                self.get(id).unwrap().blocked = false;
                self.mark_dirty(id);
            }
            if ready & EPOLLIN != 0 && !self.closing {
                self.read(id, run);
            }
        }
        Ok(!events.is_empty())
    }

    /// The answer to a request `run` returned `Later` for. Dropped if the client is gone.
    pub fn respond(&mut self, id: ConnId, answer: &[u8]) {
        if let Some(c) = self.get(id) {
            c.owed -= 1;
            c.out.extend_from_slice(answer);
            self.answered(id);
        }
    }

    /// One send per connection with answers waiting; what a socket will not take waits until it has room. A connection
    /// that drained under `OUT_SOFT` runs the requests it held back. False if there was nothing to do.
    pub fn flush(&mut self, run: &mut impl Handler) -> bool {
        let closing = self.closing;
        let mut at = 0;
        while at < self.dirty.len() {
            let id = self.dirty[at];
            at += 1;
            let Some(c) = self.get(id) else { continue };
            c.dirty = false;
            if c.unread() > 0 || c.s.owes() {
                match c.s.write(&c.out[c.sent..]) {
                    Ok(n) => c.sent += n,
                    Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => {}
                    Err(_) => {
                        self.close(id);
                        continue;
                    }
                }
                c.blocked = c.unread() > 0 || c.s.owes();
                if c.unread() == 0 || c.sent > OUT_SOFT {
                    c.out.drain(..c.sent);
                    c.sent = 0;
                }
            }
            if !c.input.is_empty() && !closing {
                let input = std::mem::take(&mut c.input);
                self.run_frames(id, input, run);
            }
            self.settle(id);
        }
        self.dirty.clear();
        at > 0
    }

    pub fn len(&self) -> usize {
        self.slots.len() - self.free.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn get(&mut self, id: ConnId) -> Option<&mut Conn> {
        self.slots[id.slot()].as_mut().filter(|c| c.id == id)
    }

    fn accept(&mut self) -> Result<(), Failed> {
        for _ in 0..ACCEPTS {
            let l = self.listener.as_ref().expect("a listener");
            match l.accept() {
                Ok((s, from)) => {
                    let _ = s.set_nodelay(true);
                    s.set_nonblocking(true).map_err(|e| ("fcntl", e))?;
                    match (&mut self.shaking, from) {
                        (Some(a), SocketAddr::V4(from)) => a.add(s, *from.ip()),
                        _ => self.add(s.into())?,
                    }
                }
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock) => break,
                Err(e) if matches!(e.kind(), ErrorKind::ConnectionAborted | ErrorKind::Interrupted) => {}
                Err(_) => {
                    // The listener stays readable, so the loop would wake for it without end.
                    self.epoll.delete(l.as_raw_fd()).map_err(CTL)?;
                    self.resting = Some(Instant::now());
                    break;
                }
            }
        }
        Ok(())
    }

    fn listen_again(&mut self) -> Result<(), Failed> {
        self.resting = None;
        let l = self.listener.as_ref().expect("a listener");
        self.epoll.add(l.as_raw_fd(), EPOLLIN, LISTENER).map_err(CTL)
    }

    fn add(&mut self, s: Stream) -> Result<(), Failed> {
        let slot = self.free.pop().unwrap_or_else(|| {
            self.slots.push(None);
            self.slots.len() - 1
        });
        self.taken += 1;
        let id = ConnId::new(slot, self.taken);
        self.epoll.add(s.as_raw_fd(), EPOLLIN, id.0).map_err(CTL)?;
        self.slots[slot] = Some(Conn {
            s,
            id,
            input: Vec::new(),
            out: Vec::new(),
            sent: 0,
            owed: 0,
            events: EPOLLIN,
            dirty: false,
            blocked: false,
            eof: false,
        });
        Ok(())
    }

    /// Closing the only descriptor of the socket also takes it out of the poll.
    fn close(&mut self, id: ConnId) {
        self.slots[id.slot()] = None;
        self.free.push(id.slot());
    }

    fn read(&mut self, id: ConnId, run: &mut impl Handler) {
        let mut scratch = std::mem::take(&mut self.scratch);
        let c = self.get(id).unwrap();
        match c.s.read(&mut scratch) {
            Ok(0) => c.eof = true,
            Ok(n) => {
                let mut input = std::mem::take(&mut c.input);
                input.extend_from_slice(&scratch[..n]);
                self.run_frames(id, input, run);
            }
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => {}
            Err(_) => self.close(id),
        }
        self.scratch = scratch;
        self.settle(id);
    }

    /// Runs whole frames until the client owes `OUT_SOFT` of unread answers; the rest wait in `input`.
    fn run_frames(&mut self, id: ConnId, mut input: Vec<u8>, run: &mut impl Handler) {
        run.ahead(&input);
        let mut at = 0;
        while input.len() - at >= 4 {
            let Some(c) = self.get(id) else { return };
            if c.unread() > OUT_SOFT {
                break;
            }
            let len = u32::from_le_bytes(input[at..at + 4].try_into().unwrap()) as usize;
            if !(HEADER..=MAX_FRAME).contains(&len) {
                self.close(id);
                return;
            }
            if input.len() - at < len {
                break;
            }
            match run.run(id, &input[at..at + len], &mut c.out) {
                Ran::Answered => self.answered(id),
                Ran::Later => c.owed += 1,
                Ran::Close => {
                    self.close(id);
                    return;
                }
            }
            at += len;
        }
        if let Some(c) = self.get(id) {
            input.drain(..at);
            c.input = input;
        }
    }

    fn answered(&mut self, id: ConnId) {
        let c = self.get(id).unwrap();
        if c.unread() > OUT_HARD {
            self.close(id);
        } else if !c.blocked {
            self.mark_dirty(id);
        }
    }

    fn mark_dirty(&mut self, id: ConnId) {
        let c = self.get(id).unwrap();
        if !c.dirty {
            c.dirty = true;
            self.dirty.push(id);
        }
    }

    /// Closes a finished connection, or watches it for what it can do next: the poll is level-triggered, so a readable
    /// socket that will not be read must leave it.
    fn settle(&mut self, id: ConnId) {
        let Some(c) = self.get(id) else { return };
        if c.eof && c.owed == 0 && c.unread() == 0 && !c.s.owes() {
            self.close(id);
            return;
        }
        let read = if !c.eof && c.unread() <= OUT_SOFT { EPOLLIN } else { 0 };
        let want = read | if c.blocked { EPOLLOUT } else { 0 };
        if want != c.events {
            c.events = want;
            let fd = c.s.as_raw_fd();
            self.epoll.modify(fd, want, id.0).expect("epoll_ctl");
        }
    }
}
