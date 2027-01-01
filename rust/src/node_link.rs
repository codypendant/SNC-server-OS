//! The sockets between a primary's shard and those of the other groups (src/core/node_link.cpp, docs/CLUSTER.md). What
//! they carry is the work of `xnode`.

use std::io::{self, ErrorKind, Read, Write};
use std::mem::{replace, take};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::os::fd::AsRawFd;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::cluster::{Home, Member};
use crate::conn::Waker;
use crate::followup::Lost;
use crate::links::Generation;
use crate::sys::{EPOLLIN, EPOLLRDHUP, Epoll, random_u64, reset_on_close};
use crate::tls::{self, Acceptor, Chan, Stream};
use crate::wal::strerror;
use crate::xnode::{Counted, Counters, Data, Do, FRAME, HELLO, Links, Me, Now, Refusals, Tag, Times};

const MS: u64 = 1_000_000;
const LISTEN_RETRY: u64 = 100 * MS;
const DIAL: Duration = Duration::from_secs(1);
const INPUT: usize = 64 << 10;
/// Tokens of the poll: 0 for a new connection or the end of a dial.
const TAKEN: u64 = 1 << 32;
const MADE: u64 = 2 << 32;

#[derive(Clone, Copy, Debug)]
pub struct Config {
    /// Where the links listen.
    pub host: Ipv4Addr,
    pub accounting: bool,
    pub times: Times,
    /// A primary that waits so long for its standby closes its links, in nanoseconds.
    pub block: u64,
}

impl Default for Config {
    fn default() -> Config {
        let times = Times { beat: 100 * MS, dead: 1000 * MS, release: 3000 * MS };
        Config { host: Ipv4Addr::LOCALHOST, accounting: true, times, block: 2000 * MS }
    }
}

crate::gauges! {
    Own "xnode_": accounting hb_ms dead_ms release_ms block_ms incarnation highest_incarnation blocked left block_leaves
    rejoins
}

#[derive(Clone, Copy, Default, Debug)]
pub struct LinkGauges {
    own: Own,
    now: Now,
    counters: Counters,
    refusals: Refusals,
    lost: Lost,
}

impl LinkGauges {
    pub fn each(&self) -> impl Iterator<Item = (&'static str, u64)> {
        let links = self.now.each().chain(self.counters.each()).chain(self.refusals.each());
        self.own.each().chain(links).chain(self.lost.each())
    }
}

/// What the links of all shards of a node share.
pub(crate) struct Shared {
    generation: Mutex<Generation>,
    /// Of each group and member. No dial waits for a member that does not answer but those to that member.
    dialers: Vec<Vec<Sender<Ask>>>,
}

/// For which link, and the connection if there is one.
type Dialed = (u32, Option<Stream>);

struct Ask {
    link: u32,
    /// There.
    shard: u16,
    to: Sender<Dialed>,
    bell: Waker,
}

impl Ask {
    fn answer(self, s: Option<Stream>) {
        let _ = self.to.send((self.link, s));
        self.bell.wake();
    }
}

impl Shared {
    pub fn new(generation: Generation, home: &Home) -> io::Result<Arc<Shared>> {
        let dialer = |m: &Member| {
            let (to, asked) = channel();
            let m = m.clone();
            thread::Builder::new().name("node-dial".into()).spawn(move || dialer(&m, asked)).map(|_| to)
        };
        let others = (0..).zip(&home.map.groups).map(|(g, of)| if g == home.group { &[][..] } else { &of.members });
        let dialers = others.map(|all| all.iter().map(dialer).collect()).collect::<io::Result<_>>()?;
        Ok(Arc::new(Shared { generation: Mutex::new(generation), dialers }))
    }
}

fn dialer(m: &Member, asked: Receiver<Ask>) {
    while let Ok(a) = asked.recv() {
        let got = dial(m, a.shard);
        let silent = got.as_ref().is_err_and(|e| e.kind() == ErrorKind::TimedOut);
        a.answer(got.ok());
        if silent {
            asked.try_iter().for_each(|a| a.answer(None));
        }
    }
}

fn dial(m: &Member, shard: u16) -> io::Result<Stream> {
    let by = Instant::now() + DIAL;
    let v4 = |a| if let SocketAddr::V4(a) = a { Some(a) } else { None };
    let at = (&*m.host, m.link_port.wrapping_add(shard)).to_socket_addrs()?.find_map(v4).ok_or(ErrorKind::NotFound)?;
    let refused = |why: &str| {
        tls::refused("node link", *at.ip(), why, false);
        ErrorKind::PermissionDenied
    };
    if !tls::may_dial(*at.ip()) {
        return Err(refused("plaintext mode dials loopback only").into());
    }
    let s = TcpStream::connect_timeout(&at.into(), DIAL)?;
    s.set_nodelay(true)?;
    let s = tls::connect(s, Chan::Link, &m.name, by).map_err(|why| refused(&why))?;
    s.socket().set_nonblocking(true)?;
    Ok(s)
}

/// In the order in which the links met them.
#[derive(Debug)]
pub(crate) enum Event {
    /// A follow-up for this shard, or one of its own exchanges that comes back.
    Arrived(Tag, Data, Counted),
    /// Who sent what has that tag is gone, and it goes too.
    Gone(Tag),
}

/// A shard's links to the other groups, while it is its group's primary and its standby is there.
pub(crate) struct NodeLinks {
    cfg: Config,
    shared: Option<Arc<Shared>>,
    wires: Option<Box<Wires>>,
    /// Those of an earlier run.
    before: Option<Links>,
    /// This shard is to have links, and was not begun.
    due: bool,
    blocked_since: Option<u64>,
    left: bool,
    /// That there is no number for them was said.
    said: bool,
    block_leaves: u64,
    rejoins: u64,
}

impl NodeLinks {
    pub fn new(cfg: Config, shared: Option<Arc<Shared>>) -> NodeLinks {
        NodeLinks {
            cfg,
            shared,
            wires: None,
            before: None,
            due: true,
            blocked_since: None,
            left: false,
            said: false,
            block_leaves: 0,
            rejoins: 0,
        }
    }

    pub fn times(&self) -> Times {
        self.cfg.times
    }

    /// None while there are none.
    pub fn links(&mut self) -> Option<&mut Links> {
        self.wires.as_mut().map(|w| &mut w.links)
    }

    pub fn fd(&self) -> Option<i32> {
        self.wires.as_ref().map(|w| w.epoll.fd())
    }

    /// How long nothing happens here by itself.
    pub fn quiet(&self, now: u64) -> Option<Duration> {
        self.wires.as_ref().map(|w| Duration::from_nanos(w.due().saturating_sub(now)))
    }

    pub fn gauges(&self, lost: Lost) -> LinkGauges {
        let (cfg, t) = (&self.cfg, self.cfg.times);
        let now = self.wires.as_ref().map(|w| &w.links);
        let any = now.or(self.before.as_ref());
        let (counters, refusals) = any.map(Links::counters).unwrap_or_default();
        let own = Own {
            accounting: cfg.accounting.into(),
            hb_ms: t.beat / MS,
            dead_ms: t.dead / MS,
            release_ms: t.release / MS,
            block_ms: cfg.block / MS,
            incarnation: now.map_or(0, Links::incarnation),
            highest_incarnation: any.map_or(0, Links::highest),
            blocked: self.blocked_since.is_some().into(),
            left: self.left.into(),
            block_leaves: self.block_leaves,
            rejoins: self.rejoins,
        };
        LinkGauges { own, now: now.map(Links::now).unwrap_or_default(), counters, refusals, lost }
    }

    fn start(&mut self, home: &Home, shard: u16, now: u64) {
        let number = self.shared.as_ref().and_then(|s| s.generation.lock().unwrap().next());
        let (Some(incarnation), Some(shared)) = (number, &self.shared) else {
            if !replace(&mut self.said, true) {
                eprintln!("snc: shard {shard}: no links incarnation generation: node links stay closed");
            }
            return;
        };
        let (accounting, times) = (self.cfg.accounting, self.cfg.times);
        let me = Me { group: home.group, shard, member: home.member, incarnation, accounting, times };
        let links = Links::new(&home.map, me, self.before.take().as_ref());
        let port = home.me().link_port.wrapping_add(shard);
        let wires = Wires::new(links, (self.cfg.host, port), shared.clone(), now);
        self.wires = Some(Box::new(wires.unwrap_or_else(|e| crate::wal::fatal("the node links", e))));
    }

    /// Closes them all. Whether there were any.
    pub fn leave(&mut self) -> bool {
        let Some(w) = self.wires.take() else { return false };
        self.before = Some(w.links);
        true
    }

    /// `blocked`: this primary waits in vain for its standby. Others are told, and after a while not held up any longer.
    pub fn block(&mut self, blocked: bool, home: &Home, shard: u16, now: u64) -> bool {
        if !blocked {
            self.blocked_since = None;
            self.links().into_iter().for_each(|l| l.block(false, now));
            if take(&mut self.left) {
                self.rejoins += 1;
                eprintln!("snc: shard {shard}: unblocked, rejoining the node links as a new instance");
                self.due = true;
            }
            let due = take(&mut self.due);
            if due {
                self.start(home, shard, now);
            }
            return due;
        }
        let since = *self.blocked_since.get_or_insert(now);
        if take(&mut self.due) {
            self.start(home, shard, now);
        }
        let Some(w) = &mut self.wires else { return false };
        w.links.block(true, now);
        if now - since < self.cfg.block {
            return false;
        }
        eprintln!("snc: shard {shard}: blocked for T_block (no standby acknowledging), leaving the node links");
        self.left = self.leave();
        self.block_leaves += 1;
        true
    }

    /// Reads what is there, up to `most` follow-ups, into `got`. Whether there was anything to do.
    pub fn poll(&mut self, paused: bool, most: u64, now: u64, got: &mut Vec<Event>) -> bool {
        self.wires.as_mut().is_some_and(|w| w.poll(paused, most, now, got))
    }

    /// Sends what is to be sent, after what `poll` brought was seen to.
    pub fn flush(&mut self, now: u64) -> bool {
        self.wires.as_mut().is_some_and(|w| w.flush(now))
    }
}

/// Closed, a socket leaves the poll too.
fn close(s: Option<Stream>, reset: bool) {
    if let Some(s) = s.filter(|_| reset) {
        let _ = reset_on_close(s.socket());
    }
}

/// The sockets of one run of a shard's links.
struct Wires {
    links: Links,
    at: (Ipv4Addr, u16),
    listener: Option<TcpListener>,
    /// When to try the port again; 0: it was not tried.
    again: u64,
    shaking: Acceptor,
    shared: Arc<Shared>,
    bell: Waker,
    dialing: (Sender<Dialed>, Receiver<Dialed>),
    epoll: Epoll,
    made: Vec<Option<Stream>>,
    taken: Vec<Option<In>>,
    paused: bool,
}

struct In {
    s: Stream,
    input: Vec<u8>,
    have: usize,
    greeted: bool,
    /// In the poll. One that hung up while nothing is read would show there for ever.
    watched: bool,
}

impl In {
    fn whole(&self) -> bool {
        self.greeted && self.have >= FRAME
    }

    fn unread(&self) -> bool {
        self.whole() || self.s.holds() || self.s.socket().peek(&mut [0]).is_ok_and(|n| n != 0)
    }

    fn drop_front(&mut self, n: usize) {
        self.input.copy_within(n..self.have, 0);
        self.have -= n;
    }
}

impl Wires {
    fn new(links: Links, at: (Ipv4Addr, u16), shared: Arc<Shared>, now: u64) -> io::Result<Wires> {
        let (shaking, bell, epoll) =
            (Acceptor::new("node link", Chan::Link, tls::MEMBER)?, Waker::new()?, Epoll::new()?);
        epoll.add(shaking.fd(), EPOLLIN, 0)?;
        epoll.add(bell.fd(), EPOLLIN, 0)?;
        let made = (0..links.count()).map(|_| None).collect();
        let (listener, dialing, taken) = (None, channel(), Vec::new());
        let mut w =
            Wires { links, at, listener, again: 0, shaking, shared, bell, dialing, epoll, made, taken, paused: false };
        w.listen(now);
        Ok(w)
    }

    fn listen(&mut self, now: u64) {
        let bound = TcpListener::bind(self.at).and_then(|l| {
            l.set_nonblocking(true)?;
            self.epoll.add(l.as_raw_fd(), EPOLLIN, 0).map(|()| l)
        });
        match bound {
            Ok(l) => {
                self.listener = Some(l);
                self.links.listens();
            }
            Err(e) => {
                if self.again == 0 {
                    let (host, port) = self.at;
                    eprintln!("snc: node link: cannot listen on {host}:{port} ({}), retrying", strerror(&e));
                }
                self.again = now + LISTEN_RETRY;
            }
        }
    }

    fn due(&self) -> u64 {
        let soon = |s: &Stream, l| s.owes() || !self.links.unsent(l).is_empty();
        let full = (0..).zip(&self.made).any(|(l, s)| s.as_ref().is_some_and(|s| soon(s, l)));
        match () {
            _ if !self.paused && self.taken.iter().flatten().any(In::whole) => 0,
            // No poll shows room in a socket here.
            _ if full => crate::clock::now_ns() + MS,
            _ if self.listener.is_none() => self.links.due().min(self.again),
            _ => self.links.due(),
        }
    }

    /// What the links want done.
    fn act(&mut self, got: &mut Vec<Event>) {
        for d in self.links.todo() {
            match d {
                Do::Dial { link, member } => {
                    let (group, shard) = self.links.peer(link);
                    let ask = Ask { link, shard, to: self.dialing.0.clone(), bell: self.bell.clone() };
                    self.shared.dialers[usize::from(group)][usize::from(member)].send(ask).expect("a dial thread");
                }
                Do::Hang { link, reset } => close(self.made[link as usize].take(), reset),
                Do::Close { conn, reset } => close(self.taken[conn].take().map(|c| c.s), reset),
                Do::Answer { conn, answer } => {
                    let c = self.taken[conn].as_mut().expect("it asked");
                    // The buffer of a new socket takes it whole, or the connection is no good.
                    if !c.s.write(&answer).is_ok_and(|n| n == answer.len()) {
                        self.lost(conn);
                    }
                }
                Do::Purge(t) => got.push(Event::Gone(t)),
            }
        }
    }

    /// One that was taken ended.
    fn lost(&mut self, conn: usize) {
        self.links.closed(conn);
        self.taken[conn] = None;
    }

    /// One that was made ended.
    fn cut(&mut self, link: u32, now: u64) {
        self.links.disconnected(link, now);
        self.made[link as usize] = None;
    }

    fn poll(&mut self, paused: bool, most: u64, now: u64, got: &mut Vec<Event>) -> bool {
        if self.paused != paused {
            self.pause(paused);
        }
        if self.listener.is_none() && now >= self.again {
            self.listen(now);
        }
        let taken = &self.taken;
        self.links.tick(now, |i| taken[i].as_ref().is_some_and(In::unread));
        self.act(got);
        let (end, mut did) = (got.len() as u64 + most, false);
        // What was read and not run is older than what the sockets have.
        for i in 0..self.taken.len() {
            if self.taken[i].as_ref().is_some_and(In::whole) && (got.len() as u64) < end {
                did = true;
                self.hear(i, end, now, got);
            }
        }
        for (token, _) in self.epoll.wait(Some(Duration::ZERO)).expect("epoll_wait") {
            did = true;
            let i = token as u32;
            match token - u64::from(i) {
                TAKEN => match &mut self.taken[i as usize] {
                    Some(c) if got.len() as u64 >= end && c.whole() => {
                        if self.paused && take(&mut c.watched) {
                            let _ = self.epoll.delete(c.s.as_raw_fd());
                        }
                    }
                    Some(_) => self.hear(i as usize, end, now, got),
                    None => {}
                },
                MADE => self.answer(i, now, got),
                _ => self.arrivals(now),
            }
        }
        did
    }

    fn pause(&mut self, on: bool) {
        self.paused = on;
        self.links.pause(on);
        let events = if on { EPOLLRDHUP } else { EPOLLIN };
        for (i, c) in (0..).zip(&mut self.taken) {
            let Some(c) = c else { continue };
            let fd = c.s.as_raw_fd();
            let _ = if replace(&mut c.watched, true) {
                self.epoll.modify(fd, events, TAKEN | i)
            } else {
                self.epoll.add(fd, events, TAKEN | i)
            };
        }
    }

    /// New connections, and dials that ended.
    fn arrivals(&mut self, now: u64) {
        self.bell.clear();
        while let Ok((link, s)) = self.dialing.1.try_recv() {
            let s = s.filter(|s| self.epoll.add(s.as_raw_fd(), EPOLLIN, MADE | u64::from(link)).is_ok());
            match s {
                Some(s) => {
                    self.links.connected(link, random_u64().max(1), now);
                    self.made[link as usize] = Some(s);
                }
                None => self.links.disconnected(link, now),
            }
        }
        while let Some(Ok((s, SocketAddr::V4(from)))) = self.listener.as_ref().map(TcpListener::accept) {
            if s.set_nodelay(true).and_then(|()| s.set_nonblocking(true)).is_ok() {
                self.shaking.add(s, *from.ip());
            }
        }
        while let Some(one) = self.shaking.take() {
            let conn = self.links.accepted(now);
            if conn == self.taken.len() {
                self.taken.push(None);
            }
            let events = if self.paused { EPOLLRDHUP } else { EPOLLIN };
            if self.epoll.add(one.s.as_raw_fd(), events, TAKEN | conn as u64).is_err() {
                self.links.closed(conn);
                continue;
            }
            self.taken[conn] = Some(In { s: one.s, input: vec![0; INPUT], have: 0, greeted: false, watched: true });
        }
    }

    /// Reads a connection that was taken, and hands on its frames until `got` has so many.
    fn hear(&mut self, conn: usize, end: u64, now: u64, got: &mut Vec<Event>) {
        while let Some(c) = &mut self.taken[conn] {
            if c.greeted {
                let mut at = 0;
                while c.have - at >= FRAME && (got.len() as u64) < end {
                    let f = c.input[at..].first_chunk().expect("a frame");
                    at += FRAME;
                    let what = self.links.frame(conn, f, now);
                    got.extend(what.map(|(tag, d, counted)| Event::Arrived(tag, d, counted)));
                }
                c.drop_front(at);
                let whole = c.whole();
                self.act(got);
                if whole {
                    return;
                }
            }
            let Some(c) = &mut self.taken[conn] else { return };
            match c.s.read(&mut c.input[c.have..]) {
                Ok(n) if n != 0 => c.have += n,
                Err(e) if e.kind() == ErrorKind::WouldBlock => return,
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                _ => return self.lost(conn),
            }
            self.links.heard(conn, now);
            if !c.greeted && self.links.hello(conn, &c.input[..c.have], now) {
                c.greeted = true;
                c.drop_front(HELLO.min(c.have));
                self.act(got);
            }
        }
    }

    /// Reads a connection that was made: an answer, and nothing after it.
    fn answer(&mut self, link: u32, now: u64, got: &mut Vec<Event>) {
        while let Some(s) = &mut self.made[link as usize] {
            let mut b = [0; 64];
            match s.read(&mut b) {
                Ok(n) if n != 0 => self.links.answered(link, &b[..n], now),
                Err(e) if e.kind() == ErrorKind::WouldBlock => return,
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                _ => return self.cut(link, now),
            }
            self.act(got);
        }
    }

    fn flush(&mut self, now: u64) -> bool {
        self.links.settle(now);
        let mut did = false;
        for link in 0..self.links.count() {
            while let Some(s) = &mut self.made[link as usize] {
                let bytes = self.links.unsent(link);
                let sent = match bytes {
                    [] if s.owes() => s.flush().map(|()| 0),
                    [] => break,
                    b => s.write(b),
                };
                match sent {
                    Ok(n) => {
                        self.links.sent(link, n);
                        did = true;
                    }
                    Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                    Err(e) if e.kind() == ErrorKind::Interrupted => {}
                    Err(_) => self.cut(link, now),
                }
            }
        }
        for conn in 0..self.taken.len() {
            let owes = self.taken[conn].as_mut().filter(|c| c.s.owes());
            if owes.is_some_and(|c| c.s.flush().is_err_and(|e| e.kind() != ErrorKind::WouldBlock)) {
                self.lost(conn);
            }
        }
        did
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cluster::{Map, parse};
    use crate::id::ObjectId;
    use crate::testdir::{TestDir, free_ports};
    use crate::types::FollowUp;

    struct End {
        links: NodeLinks,
        home: Home,
        got: Vec<Event>,
        _dir: TestDir,
    }

    impl End {
        fn new(map: &Arc<Map>, group: u16) -> End {
            let home = Home { map: map.clone(), group, member: 0 };
            let d = TestDir::new("node-link");
            std::fs::create_dir(d.path()).unwrap();
            let mut g = Generation::open(&Default::default(), Some(d.path()), true).unwrap().unwrap();
            g.store().unwrap();
            let shared = Shared::new(g, &home).unwrap();
            End { links: NodeLinks::new(Config::default(), Some(shared)), home, got: Vec::new(), _dir: d }
        }

        fn turn(&mut self, paused: bool, most: u64) {
            let now = crate::clock::now_ns();
            self.links.block(false, &self.home, 0, now);
            self.links.poll(paused, most, now, &mut self.got);
            self.links.flush(now);
        }

        fn bound(&mut self) -> bool {
            self.links.links().is_some_and(|l| l.ready(0))
        }
    }

    /// More than the sockets hold between two shards, one of which now and then reads nothing for longer than `dead`.
    #[test]
    fn a_full_link_loses_nothing_and_a_pause_ends_none() {
        let (a, b) = (free_ports(1), free_ports(1));
        let map = Arc::new(Map::new(parse(&format!("127.0.0.1:{a}:1,127.0.0.1:{b}:1")).unwrap()).unwrap());
        let (mut a, mut b) = (End::new(&map, 0), End::new(&map, 1));
        while !(a.bound() && b.bound()) {
            a.turn(false, 1);
            b.turn(false, 1);
        }
        let of = |n| {
            let what = FollowUp { op: 1, fail_op: 0, len: 16, args: [n, 0] };
            Data { source: ObjectId::NULL, target: ObjectId::NULL, what, epoch: 1 }
        };
        const ALL: u64 = 200_000;
        let (mut sent, mut seen, mut full, begun) = (0, 0, false, Instant::now());
        while seen < ALL {
            let links = a.links.links().unwrap();
            while sent < ALL && links.room(0) {
                links.push_counted(0, of(sent), crate::clock::now_ns());
                sent += 1;
            }
            full |= sent < ALL;
            a.turn(false, 1);
            b.turn(begun.elapsed() < Duration::from_millis(1500), 7);
            assert!(b.got.len() <= 7);
            for e in b.got.drain(..) {
                let Event::Arrived(tag, d, Counted::There) = e else { panic!("{e:?}") };
                assert_eq!(d, of(seen));
                seen += 1;
                b.links.links().unwrap().dispose(tag);
            }
        }
        while a.links.links().unwrap().live() != 0 {
            a.turn(false, 1);
            b.turn(false, 1);
        }
        assert!(full && begun.elapsed() > Duration::from_millis(1500));
        for end in [&a, &b] {
            let g: std::collections::BTreeMap<_, _> = end.links.gauges(Lost::default()).each().collect();
            assert_eq!((g["xnode_bindings"], g["xnode_out_resets"], g["xnode_silence_closes"]), (1, 0, 0));
        }
    }
}
