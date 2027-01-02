//! One shard's thread: its clients, its objects, and the requests that belong to other shards.

use std::collections::VecDeque;
use std::mem::{replace, take};
use std::sync::atomic::Ordering::{AcqRel, Acquire, Relaxed, Release};
use std::sync::atomic::{AtomicBool, AtomicU16};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Barrier};
use std::thread;
use std::time::{Duration, Instant};

use snc_core::clock;
use snc_core::conn::{ConnId, Conns, Failed, Frames, HEADER, Handler, Ran, Waker};
use snc_core::ring::{Inbox, Port, Requests, mesh};
use snc_core::trace;
use snc_core::{
    Durability, ExecOptions, Item, MAX_KEY, ObjectId, Parcel, Pending, SLOTS, Seq, Shard, Status, is_index,
    is_mutation, is_read, owner,
};

use crate::gauges::{self, Board, Live};
use crate::moves::{DROPPED, DROPS};

/// `snc_server`'s: slots of a ring, and as many messages behind it. A turn takes `TURN` of each ring.
const RING: usize = 1024;
const TURN: usize = 32;
/// A request with longer arguments, or an expected version, takes a place in the ring of its own.
const BATCH_ARGS: usize = 16;
const IDLE_SPIN: Duration = Duration::from_micros(50);
const SPARE: usize = 16;
/// Turns after a stop in which requests that already arrived are still read.
const STOP_TURNS: u32 = 64;

const EXEC: u8 = 1;
const CREATE: u8 = 2;
const DELETE: u8 = 3;
const TOPOLOGY: u8 = 4;
const CLUSTER: u8 = 5;
const INDEX: u8 = 6;
const OPEN: u8 = 7;
const RESP: u8 = 16;
const ALLOW_UNDURABLE: u8 = 1;
const APPLIED: u8 = 2;
const SEQUENCED: u8 = 4;
const DURABLE: u8 = 1;
const FORWARDED: u8 = 2;
const REPLAYED: u8 = 4;
/// Before the arguments of a sequenced request: the session and the number.
const SEQ_PREFIX: usize = 24;

/// `kMaxIndexResults`, and what precedes the key of a lookup: that number and 4 bytes of 0.
const MAX_FOUND: u32 = 4096;
const LOOKUP_PREFIX: usize = 8;
/// What a lookup counts for among the waiting bytes, as C++ counts it.
const LOOKUP: u64 = 64;
/// Of a member's host in the answer to `CLUSTER`.
const HOST: usize = 64;

/// Where an answer goes.
#[derive(Clone, Copy)]
struct Asker {
    shard: u16,
    to: To,
    req_id: u64,
    /// The client could have asked the owner itself.
    forwarded: bool,
    numbered: bool,
}

/// The kind of an answer that is not sent (tests).
const LOST: u8 = 0;

fn lost(frame: &[u8]) -> bool {
    frame[4] == LOST
}

#[derive(Clone, Copy, PartialEq)]
enum To {
    Client(ConnId),
    /// A part of that lookup in `State::lookups`.
    Lookup(usize),
}

/// A lookup every shard answers a part of.
struct Lookup {
    client: Asker,
    max: usize,
    /// Shards that have not answered.
    left: u16,
    status: Status,
    found: Vec<u8>,
    /// What it counts for in the shard's waiter bytes.
    kept: u64,
}

struct Call<A> {
    kind: u8,
    id: ObjectId,
    op: u32,
    opts: ExecOptions,
    args: A,
}

type Request = (Asker, Call<Vec<u8>>);

enum Msg {
    Run(Vec<Request>),
    Answers(Answers),
    FollowUps(u16, Parcel),
}

/// Finished frames, one after another, for the receiver's clients.
#[derive(Default)]
struct Answers {
    to: Vec<To>,
    frames: Vec<u8>,
}

impl Answers {
    fn each(&self) -> impl Iterator<Item = (To, &[u8])> {
        self.to.iter().copied().zip(Frames(&self.frames))
    }
}

impl From<Request> for Msg {
    fn from(r: Request) -> Msg {
        Msg::Run(vec![r])
    }
}

impl From<Vec<Request>> for Msg {
    fn from(r: Vec<Request>) -> Msg {
        Msg::Run(r)
    }
}

#[derive(Clone, Copy)]
pub struct Config {
    /// Mint only IDs the entry shard owns.
    pub mint_local: bool,
    pub group_commit: Duration,
    pub spin: bool,
    /// How many requests may be at other shards at once.
    pub pending_budget: u64,
}

/// Runs on the shard's thread, between two turns.
type Task = Box<dyn FnOnce(&mut State) + Send>;

/// How another thread reaches a shard.
pub struct Desk {
    pub board: Arc<Board>,
    tasks: Sender<Task>,
    waker: Waker,
}

impl Desk {
    pub fn post(&self, f: impl FnOnce(&mut State) + Send + 'static) {
        self.tasks.send(Box::new(f)).expect("a shard thread");
        self.waker.wake();
    }

    /// Waits for the shard to come to it.
    pub fn ask<R: Send + 'static>(&self, f: impl FnOnce(&mut State) -> R + Send + 'static) -> R {
        let (tx, rx) = channel();
        self.post(move |s| drop(tx.send(f(s))));
        rx.recv().expect("a shard thread")
    }
}

/// How the shards end together.
pub struct Stop {
    asked: AtomicBool,
    /// Shards that take no more requests and have every answer they asked another shard for.
    settled: AtomicU16,
    over: Barrier,
}

impl Stop {
    pub fn new(shards: u16) -> Stop {
        Stop { asked: AtomicBool::new(false), settled: AtomicU16::new(0), over: Barrier::new(usize::from(shards) + 1) }
    }

    /// Returns once every request taken in is answered and every record is durable.
    pub fn stop(&self, wakers: &[Waker]) {
        self.asked.store(true, Release);
        wakers.iter().for_each(Waker::wake);
        self.over.wait();
    }
}

pub struct Worker<'a> {
    inbox: Inbox<Msg>,
    tasks: Receiver<Task>,
    board: Arc<Board>,
    state: State,
    wakers: &'a [Waker],
    stop: &'a Stop,
    cfg: Config,
}

pub struct State {
    id: u16,
    shards: u16,
    pub shard: Shard,
    mint_local: bool,
    pending_budget: u64,
    /// Requests at other shards.
    pending: u64,
    pending_peak: u64,
    refused_pending: u64,
    refused_followup: u64,
    refused_ring: u64,
    /// Lookups under way, and the places free for the next.
    lookups: Vec<Option<Lookup>>,
    free: Vec<usize>,
    lookup_overloaded: u64,
    requests: Requests<Request, Msg>,
    /// This primary was replaced, and what waited is answered.
    withdrawn: bool,
    /// Answers waiting for the WAL, in log order; admission bounds them.
    waiting: VecDeque<(Asker, Pending)>,
    /// Answers to send to each shard at the end of the turn.
    answers: Vec<Answers>,
    spare: Vec<Answers>,
}

pub fn team<'a>(shards: Vec<Shard>, wakers: &'a [Waker], stop: &'a Stop, cfg: Config) -> (Vec<Worker<'a>>, Vec<Desk>) {
    let n = shards.len();
    let one = |((port, shard), id): ((Port<Msg>, Shard), u16)| {
        let (tx, tasks) = channel();
        let board = Arc::new(Board::default());
        let desk = Desk { board: board.clone(), tasks: tx, waker: wakers[usize::from(id)].clone() };
        let worker = Worker {
            inbox: port.inbox,
            tasks,
            board,
            state: State {
                id,
                shards: n as u16,
                shard,
                mint_local: cfg.mint_local,
                pending_budget: cfg.pending_budget,
                pending: 0,
                pending_peak: 0,
                refused_pending: 0,
                refused_followup: 0,
                refused_ring: 0,
                lookups: Vec::new(),
                free: Vec::new(),
                lookup_overloaded: 0,
                requests: Requests::new(port.outbox),
                withdrawn: false,
                waiting: VecDeque::new(),
                answers: (0..n).map(|_| Answers::default()).collect(),
                spare: Vec::new(),
            },
            wakers,
            stop,
            cfg,
        };
        (worker, desk)
    };
    mesh(n, RING, RING).into_iter().zip(shards).zip(0..).map(one).unzip()
}

impl Worker<'_> {
    /// Runs what arrived and answers what is durable; the WAL is synced on its own thread meanwhile. Idle, it polls
    /// for `IDLE_SPIN` before it sleeps. After a stop the thread stays, so that the admin port finds its desk.
    pub fn serve(self, mut conns: Conns) -> Result<(), Failed> {
        let Worker { mut inbox, tasks, board, state: mut s, wakers, stop, cfg } = self;
        let (mut published, mut cost) = (Instant::now(), Duration::ZERO);
        s.publish(&board, published);
        let mut watched = [None; 3];
        let mut idle: Option<Instant> = None;
        let mut queued = false;
        let mut answered = s.shard.durable_lsn();
        let (mut stopping, mut closed, mut settled) = (0, false, false);
        loop {
            let sleep = !cfg.spin
                && !queued
                && !s.shard.gathering()
                && !s.shard.checkpointing()
                && idle.is_some_and(|t| t.elapsed() >= IDLE_SPIN)
                && inbox.going_to_sleep();
            let now = Instant::now();
            if sleep || now - published >= gauges::PUBLISH.max(4 * cost) {
                s.publish(&board, now);
                published = Instant::now();
                cost = published - now;
            }
            if sleep && s.shard.link_fds() != watched {
                for (fd, was) in s.shard.link_fds().into_iter().zip(&mut watched).filter(|(fd, was)| fd != *was) {
                    fd.map_or(Ok(()), |fd| conns.watch(fd))?;
                    *was = fd;
                }
            }
            let wait = if sleep {
                board.asleep();
                s.shard.link_quiet()
            } else {
                Some(Duration::ZERO)
            };
            let asked = stop.asked.load(Acquire);
            let mut turn = Turn::begin();
            let mut did = conns.poll(wait, &mut s)?;
            if sleep {
                turn = Turn::begin();
            }
            turn.lap(POLL);
            if asked {
                stopping = STOP_TURNS.min(stopping + 1);
                if !closed && (!did || stopping == STOP_TURNS) {
                    closed = true;
                    conns.close_to_requests();
                }
            }
            if sleep {
                inbox.woke();
                board.awake(clock::now_ns());
            }
            while let Ok(task) = tasks.try_recv() {
                task(&mut s);
                turn.injected += 1;
                did = true;
            }
            turn.lap(INJECT);
            did |= inbox.drain(TURN, |m| match m {
                Msg::Run(mut all) => {
                    let from = usize::from(all[0].0.shard);
                    let gone = s.shard.fenced();
                    s.shard.prefetch(all.iter().map(|(_, c)| c.id));
                    for (to, call) in all.drain(..) {
                        let op = (call.kind == EXEC).then_some(call.op);
                        let refused = call.kind != INDEX && s.shard.refuses_forwarded(op);
                        // A promotion, or the end of a leave, does not reach all shards at once.
                        let why = s.shard.refuses(call.kind == EXEC && is_read(call.op));
                        s.collect(to, |s, out| match (gone, refused) {
                            (true, _) if call.kind == INDEX => s.refusal(to, Status::Fenced, call.id, out),
                            (true, _) => s.refusal(to, Status::Standby, call.id, out),
                            (_, true) => s.overloaded(to, call.kind, call.id, out),
                            _ if let Some(why) = why => {
                                s.refusal(to, why, if call.kind == CREATE { ObjectId::NULL } else { call.id }, out)
                            }
                            _ => s.call(to, &call, out),
                        });
                    }
                    s.requests.reuse(all);
                    // Its clients wait: they get these before the other messages here are run.
                    s.send_answers(from);
                    s.requests.outbox.publish(from);
                }
                Msg::Answers(all) => {
                    s.pending -= all.to.iter().filter(|t| matches!(t, To::Client(_))).count() as u64;
                    all.each().for_each(|(to, f)| s.deliver(to, f, &mut conns));
                    s.reuse(all);
                }
                Msg::FollowUps(from, p) => {
                    s.shard.prefetch(p.items.iter().map(Item::target));
                    s.shard.arrive(from, p);
                }
            });
            turn.lap(DRAIN);
            did |= s.shard.run_follow_ups();
            did |= s.shard.poll_link();
            did |= s.shard.poll_node_links(s.waiting.front().map(|(_, p)| p.wait_lsn()));
            did |= s.shard.poll_commit(if stopping == 0 { cfg.group_commit } else { Duration::ZERO });
            did |= s.shard.step_checkpoint();
            turn.lap(IO);
            for dst in (0..s.shards).filter(|&d| d != s.id) {
                let p = s.shard.parcel(dst);
                if !p.is_empty() {
                    s.requests.outbox.deliver(dst.into(), Msg::FollowUps(s.id, p));
                    did = true;
                }
            }
            let withdraws = s.shard.fenced() && !s.withdrawn;
            if withdraws || s.shard.durable_lsn() != answered {
                answered = s.shard.durable_lsn();
                did = true;
                if withdraws {
                    s.withdraw();
                }
                while s.waiting.front().is_some_and(|(_, p)| p.wait_lsn() <= answered) {
                    let (to, p) = s.waiting.pop_front().unwrap();
                    s.collect(to, |s, out| s.settle(to, p, out));
                }
                let mine = take(&mut s.answers[usize::from(s.id)]);
                mine.each().for_each(|(to, f)| s.deliver(to, f, &mut conns));
            }
            for (to, call) in s.requests.end_turn() {
                match to.to {
                    To::Client(_) => (s.pending, s.refused_ring) = (s.pending - 1, s.refused_ring + 1),
                    To::Lookup(_) => s.lookup_overloaded += 1,
                }
                let mut f = Vec::new();
                s.overloaded(to, call.kind, call.id, &mut f);
                s.deliver(to.to, &f, &mut conns);
                did = true;
            }
            (0..wakers.len()).for_each(|dst| s.send_answers(dst));
            queued = s.requests.outbox.flush(|dst| wakers[dst].wake());
            // After the rings: the other shards work while this one is in the kernel.
            did |= conns.flush(&mut s);
            turn.lap(PUBLISH);
            turn.trace(s.id);
            if closed {
                if !settled && s.pending == 0 && s.free.len() == s.lookups.len() {
                    settled = true;
                    stop.settled.fetch_add(1, AcqRel);
                    wakers.iter().for_each(Waker::wake);
                }
                if stop.settled.load(Acquire) == s.shards && s.waiting.is_empty() && s.shard.standby_has_all() {
                    s.shard.commit();
                    stop.over.wait();
                    loop {
                        thread::park();
                    }
                }
            }
            if did {
                idle = None;
            } else {
                idle.get_or_insert_with(Instant::now);
                thread::yield_now();
            }
        }
    }
}

const DRAIN: usize = 0;
const INJECT: usize = 1;
const IO: usize = 2;
const POLL: usize = 3;
const PUBLISH: usize = 4;

/// How long the parts of a turn took, for `SNC_TRACE`: what the other shards sent, tasks, the log with follow-ups and
/// checkpoint, the clients' requests, and what goes out.
#[derive(Default)]
struct Turn {
    at: u64,
    took: [u64; 5],
    injected: u32,
}

impl Turn {
    fn begin() -> Turn {
        Turn { at: if trace::on() { clock::now_ns() } else { 0 }, ..Turn::default() }
    }

    fn lap(&mut self, part: usize) {
        if trace::on() {
            let now = clock::now_ns();
            self.took[part] = now - self.at;
            self.at = now;
        }
    }

    /// One long enough to delay an admin request.
    fn trace(&self, shard: u16) {
        let total: u64 = self.took.iter().sum();
        if total >= 20_000_000 {
            let ms = |ns: u64| ns as f64 / 1e6;
            let (total, [drain, inject, io, poll, publish]) = (ms(total), self.took.map(ms));
            trace::emit(format_args!(
                "shard_long_iter shard={shard} total_ms={total:.1} drain_ms={drain:.1} inject_ms={inject:.1} injected={} \
                 io_ms={io:.1} poll_ms={poll:.1} publish_ms={publish:.1}",
                self.injected
            ));
        }
    }
}

fn u32_at(f: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(f[at..at + 4].try_into().unwrap())
}

fn u64_at(f: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(f[at..at + 8].try_into().unwrap())
}

impl Handler for State {
    fn ahead(&self, input: &[u8]) {
        let ids = Frames(input).filter(|f| matches!(f[4], EXEC | DELETE)).map(|f| ObjectId::from_bytes(&f[24..40]));
        self.shard.prefetch(ids.filter(|&id| self.shard.owns(id)));
    }

    fn run(&mut self, conn: ConnId, frame: &[u8], out: &mut Vec<u8>) -> Ran {
        let at = out.len();
        match self.frame(conn, frame, out) {
            None => Ran::Close,
            Some(true) => {
                if lost(&out[at..]) {
                    out.truncate(at);
                }
                Ran::Answered
            }
            Some(false) => Ran::Later,
        }
    }
}

impl State {
    fn send_answers(&mut self, dst: usize) {
        if !self.answers[dst].to.is_empty() {
            let next = self.spare.pop().unwrap_or_default();
            self.requests.outbox.deliver(dst, Msg::Answers(replace(&mut self.answers[dst], next)));
        }
    }

    /// This primary was replaced: only the new one knows whether what waits here has happened.
    fn withdraw(&mut self) {
        self.withdrawn = true;
        eprintln!("snc: shard {}: fenced (a newer primary exists), leaving the data plane", self.id);
        while let Some((to, p)) = self.waiting.pop_front() {
            let r = self.shard.fence_off(p);
            self.collect(to, |s, out| s.refusal(to, r.status, r.id, out));
        }
    }

    /// Keeps buffers another shard allocated. Freed here instead, they make both threads wait for one malloc arena.
    fn reuse(&mut self, mut a: Answers) {
        if self.spare.len() < SPARE {
            a.to.clear();
            a.frames.clear();
            self.spare.push(a);
        }
    }

    /// Puts what `answer` writes with the other answers for that shard; false: it has none yet.
    fn collect(&mut self, to: Asker, answer: impl FnOnce(&mut State, &mut Vec<u8>) -> bool) {
        let mut a = take(&mut self.answers[usize::from(to.shard)]);
        if answer(self, &mut a.frames) {
            a.to.push(to.to);
        }
        self.answers[usize::from(to.shard)] = a;
    }

    /// A client's request: appends its answer, or false when that comes later. None: the connection has to go.
    fn frame(&mut self, conn: ConnId, f: &[u8], out: &mut Vec<u8>) -> Option<bool> {
        let (kind, flags, target) = (f[4], f[5], ObjectId::from_bytes(&f[24..40]));
        let mut to =
            Asker { shard: self.id, to: To::Client(conn), req_id: u64_at(f, 16), forwarded: false, numbered: false };
        let mut args = &f[HEADER..];
        let mut session = None;
        let whole = match kind {
            TOPOLOGY => return Some(self.frame_of(to, Status::Ok, &self.topology(), out)),
            CLUSTER => return Some(self.frame_of(to, Status::Ok, &self.cluster(), out)),
            INDEX => flags & SEQUENCED == 0,
            OPEN => flags == 0 && args.is_empty(),
            _ => true,
        };
        if whole && kind == INDEX {
            return Some(self.look_up(to, u32_at(f, 8), args, out));
        }
        if whole && flags & SEQUENCED != 0 {
            let prefix = args.split_at_checked(SEQ_PREFIX);
            session = prefix.map(|(p, _)| Seq { session: ObjectId::from_bytes(&p[..16]), n: u64_at(p, 16) });
            session = session.filter(|s| !s.session.is_null());
            args = prefix.map_or(args, |(_, rest)| rest);
        }
        if !whole || (flags & SEQUENCED != 0 && session.is_none()) {
            return Some(self.refusal(to, Status::BadArgs, ObjectId::NULL, out));
        }
        to.numbered = session.is_some();
        if session.is_some_and(|s| !self.shard.newest_connection(s.session, conn.0)) {
            return None;
        }
        let (what, here) = (u32_at(f, 8), self.shard.owns(target));
        // Whatever this node may do now, the client must go elsewhere. Not with a numbered request: it may have run here
        // before the slot went, and told to go, the client sends it there as a new one.
        let far =
            (matches!(kind, EXEC | DELETE) || (kind == CREATE && !target.is_null())) && self.shard.foreign(target);
        let numbered = session.is_some() && kind != DELETE;
        if far && !numbered && !self.shard.closed(kind == EXEC) {
            to.forwarded = !here;
            if kind != EXEC && self.shard.crowded() && self.shard.authorized() {
                self.refused_followup += 1;
                return Some(self.overloaded(to, kind, target, out));
            }
            let p = self.shard.moved(target, kind == CREATE);
            return Some(self.settle(to, p, out));
        }
        let mine = here || kind == OPEN || (kind == CREATE && session.is_some());
        let refused = self.shard.refuses(kind == EXEC && is_read(what));
        // Another shard has its own link, and its own leave to read.
        if let Some(why) =
            refused.filter(|&why| matches!(kind, EXEC | CREATE | DELETE | OPEN) && (mine || why == Status::Standby))
        {
            if let Some(s) = session {
                self.shard.refuse_later(s.session, conn.0);
            }
            to.forwarded = !here && kind != OPEN && (kind != CREATE || !target.is_null());
            let id = if matches!(kind, EXEC | DELETE) { target } else { ObjectId::NULL };
            return Some(self.refusal(to, why, id, out));
        }
        let read = kind == EXEC && here && is_read(what);
        if matches!(kind, EXEC | CREATE | DELETE) && !read && self.shard.crowded() && self.shard.authorized() {
            let numbered = session.filter(|_| kind == CREATE || (kind == EXEC && here && is_mutation(what)));
            let ran = numbered.and_then(|s| self.shard.repeat(s, kind == CREATE, what, target, u64_at(f, 40), args));
            if let Some(p) = ran {
                return Some(self.settle(to, p, out));
            }
            self.refused_followup += 1;
            return Some(self.overloaded(to, kind, target, out));
        }
        let near = kind == CREATE && !target.is_null();
        to.forwarded = kind != OPEN && (kind != CREATE || near) && !here;
        if far
            && kind == CREATE
            && let Some(s) = session
        {
            let ran = here.then(|| self.shard.repeat(s, true, what, target, u64_at(f, 40), args));
            let p = ran.flatten().unwrap_or_else(|| self.shard.moved(target, true));
            return Some(self.settle(to, p, out));
        }
        if session.is_some() && to.forwarded && matches!(kind, EXEC | CREATE) {
            // Numbers are per shard and connection: on the way to another shard they could change places.
            if near {
                self.shard.mint(|_, slot| slot == target.slot()); // a refused create leaves a gap
            }
            return Some(self.refusal(to, Status::NotOwner, if near { ObjectId::NULL } else { target }, out));
        }
        if kind == CREATE
            && let Some(seq) = session
        {
            let p = self.shard.create_in(seq, target, what, u64_at(f, 40), args);
            return Some(self.settle(to, p, out));
        }
        let id = match kind {
            EXEC | DELETE => Some(target),
            OPEN => {
                let p = self.shard.open_session();
                return Some(self.settle(to, p, out));
            }
            CREATE if near => self.shard.mint(|_, slot| slot == target.slot()),
            CREATE if self.mint_local => self.shard.new_id(true).or_else(|| self.shard.new_id(false)),
            CREATE => self.shard.new_id(false),
            _ => return Some(self.refusal(to, Status::BadArgs, target, out)),
        };
        let Some(id) = id else {
            let p = self.shard.no_slots();
            return Some(self.settle(to, p, out));
        };
        let opts = ExecOptions {
            expected_version: u64_at(f, 40),
            durability: if flags & APPLIED != 0 { Durability::Applied } else { Durability::Durable },
            allow_undurable: flags & ALLOW_UNDURABLE != 0,
            session,
        };
        let call = Call { kind, id, op: what, opts, args };
        if self.shard.owns(id) {
            // A create whose object turns out to be this shard's.
            return Some(match refused {
                Some(why) => self.refusal(to, why, ObjectId::NULL, out),
                None => self.call(to, &call, out),
            });
        }
        if self.pending >= self.pending_budget {
            self.refused_pending += 1;
            return Some(self.overloaded(to, kind, id, out));
        }
        self.pending += 1;
        self.pending_peak = self.pending_peak.max(self.pending);
        let call = Call { kind, id, op: call.op, opts, args: call.args.to_vec() };
        let owner = self.shard.owner(id).into();
        if kind == EXEC && args.len() <= BATCH_ARGS && opts.expected_version == 0 {
            self.requests.batch(owner, (to, call));
        } else {
            self.requests.direct(owner, (to, call));
        }
        Some(false)
    }

    /// Sends an answer on its way: to its client, or into the lookup it is a part of.
    fn deliver(&mut self, to: To, frame: &[u8], conns: &mut Conns) {
        let (to, whole) = match to {
            To::Client(c) => return conns.respond(c, if lost(frame) { &[] } else { frame }),
            To::Lookup(i) => match self.part(i, frame) {
                Some(l) => l,
                None => return,
            },
        };
        let To::Client(c) = to.to else { unreachable!("lookups are clients'") };
        conns.respond(c, &whole);
    }

    /// A client's lookup: asks every shard. True once it is answered into `out`.
    fn look_up(&mut self, client: Asker, index: u32, args: &[u8], out: &mut Vec<u8>) -> bool {
        let formed = args.len() >= LOOKUP_PREFIX && (1..=MAX_FOUND).contains(&u32_at(args, 0)) && u32_at(args, 4) == 0;
        if let Some(why) = self.shard.refuses(false).filter(|_| formed) {
            return self.refusal(client, why, ObjectId::NULL, out);
        }
        if !formed || args.len() - LOOKUP_PREFIX > MAX_KEY || !is_index(index) {
            return self.refusal(client, Status::BadArgs, ObjectId::NULL, out);
        }
        let kept = if self.shards > 1 { LOOKUP } else { 0 };
        if kept != 0 && !self.shard.keep(kept) {
            return self.refusal(client, Status::Overloaded, ObjectId::NULL, out);
        }
        let max = u32_at(args, 0) as usize;
        let i = self.free.pop().unwrap_or_else(|| {
            self.lookups.push(None);
            self.lookups.len() - 1
        });
        self.lookups[i] = Some(Lookup { client, max, left: self.shards, status: Status::Ok, found: Vec::new(), kept });
        let to = Asker { shard: self.id, to: To::Lookup(i), req_id: 0, forwarded: false, numbered: false };
        let call = |args| Call { kind: INDEX, id: ObjectId::NULL, op: index, opts: ExecOptions::default(), args };
        for s in (0..self.shards).filter(|&s| s != self.id) {
            self.requests.direct(s.into(), (to, call(args.to_vec())));
        }
        let mut mine = Vec::new();
        if self.call(to, &call(args.to_vec()), &mut mine)
            && let Some((_, whole)) = self.part(i, &mine)
        {
            out.extend(whole);
            return true;
        }
        false
    }

    /// One shard's part of a lookup. Some: it was the last one, and this is the client's answer. A lookup one shard
    /// could not answer is refused, never answered in part.
    fn part(&mut self, i: usize, frame: &[u8]) -> Option<(Asker, Vec<u8>)> {
        let l = self.lookups[i].as_mut().expect("a lookup under way");
        let (status, ids) = (u16::from_le_bytes([frame[6], frame[7]]), &frame[HEADER..]);
        l.left -= 1;
        if status == Status::Fenced as u16 {
            l.status = Status::Fenced;
        } else if status == Status::Stale as u16 {
            l.status = Status::Stale;
        } else if status != Status::Ok as u16 {
            l.status = Status::Overloaded; // the only other refusal of a part
        } else if l.status == Status::Ok && !ids.is_empty() {
            if l.left == 0 || self.shard.keep(ids.len() as u64) {
                l.kept += if l.left == 0 { 0 } else { ids.len() as u64 };
                l.found.extend_from_slice(ids);
            } else {
                l.status = Status::Overloaded;
            }
        }
        if l.left != 0 {
            return None;
        }
        let mut l = self.lookups[i].take().unwrap();
        self.free.push(i);
        self.shard.let_go(l.kept);
        l.found.truncate(if l.status == Status::Ok { l.max * 16 } else { 0 });
        let mut out = Vec::new();
        self.frame_of(l.client, l.status, &l.found, &mut out);
        Some((l.client, out))
    }

    /// Runs a call on an object of this shard and appends its answer, or false if it waits for the WAL. Whether this
    /// node may serve it was asked where it arrived, and only there (D-25).
    fn call<A: AsRef<[u8]>>(&mut self, to: Asker, c: &Call<A>, out: &mut Vec<u8>) -> bool {
        let p = match c.kind {
            EXEC => self.shard.execute(c.id, c.op, c.args.as_ref(), c.opts),
            CREATE => self.shard.create_as(c.id, c.op, c.args.as_ref()),
            DELETE => self.shard.delete(c.id, c.opts),
            INDEX => {
                let (max, key) = c.args.as_ref().split_at(LOOKUP_PREFIX);
                self.shard.lookup(c.op, key, u32_at(max, 0) as usize, to.shard != self.id)
            }
            _ => unreachable!("checked where it arrived"),
        };
        self.settle(to, p, out)
    }

    /// Appends the answer if it is durable; else it waits.
    fn settle(&mut self, to: Asker, p: Pending, out: &mut Vec<u8>) -> bool {
        let p = if to.shard == self.id { p } else { p.away() };
        match self.shard.ready(p) {
            Ok(r) => {
                let flags = if r.durable { DURABLE } else { 0 } | if r.replayed { REPLAYED } else { 0 };
                self.answer(to, flags, r.status, r.app_code, r.id, r.version, &r.result, out)
            }
            Err(p) => {
                let at = self.waiting.partition_point(|(_, w)| w.wait_lsn() <= p.wait_lsn());
                self.waiting.insert(at, (to, p));
                false
            }
        }
    }

    /// Messages that found the ring to their shard full and wait behind it.
    pub fn overflow(&self) -> usize {
        self.requests.outbox.overflow_queued()
    }

    fn publish(&self, to: &Board, now: Instant) {
        let s = &self.shard;
        to.publish(&self.live(now), s.part_gauges(), &s.intake_gauges(), &s.link_gauges());
    }

    fn live(&self, now: Instant) -> Live {
        let s = self.shard.stats();
        let mut live = Live {
            refused_followup: self.refused_followup,
            refused_ring: self.refused_ring,
            refused_waiter: s.refused_waiter,
            refused_replay: s.refused_replay,
            refused_wal_buffer: s.refused_wal_buffer,
            waiters_now: s.waiters,
            waiters_peak: s.waiters_peak,
            waiter_bytes_now: s.waiter_bytes,
            waiter_bytes_peak: s.waiter_bytes_peak,
            refused_pending: self.refused_pending,
            gather_overloaded: self.lookup_overloaded,
            index_pending: self.shard.index_pending() as u64,
            pending_now: self.pending,
            pending_peak: self.pending_peak,
            published_ns: clock::at_ns(now),
            ..Live::default()
        };
        if let Some(w) = self.shard.wal() {
            let s = w.stats();
            live.wal_present = 1;
            live.wal_direct = w.direct().into();
            live.wal_active_bytes_now = w.active_bytes() as u64;
            live.wal_active_bytes_peak = s.active_bytes_peak as u64;
            live.wal_buffer_cap_bytes = s.capacity as u64;
            live.wal_next_lsn = w.next_lsn();
            live.wal_durable_lsn = w.durable_lsn();
            live.wal_undurable = w.next_lsn() - 1 - w.durable_lsn();
            live.wal_flushes = s.flushes;
            live.wal_flush_ewma_us = s.flush_ewma_us as u64;
            live.wal_flush_max_us = s.flush_max_us;
            live.wal_flush_since_ns = w.flushing().map_or(0, clock::at_ns);
        }
        live
    }

    fn topology(&self) -> Vec<u8> {
        let mut b = self.shard.map_epoch().to_le_bytes().to_vec();
        b.extend_from_slice(&self.shards.to_le_bytes());
        b.extend_from_slice(&[0; 2]);
        b.extend((0..SLOTS as u16).flat_map(|slot| (slot % self.shards).to_le_bytes()));
        b
    }

    /// `ClusterBody` and its entries: who owns each slot, and where every member is. Zeros outside a cluster.
    fn cluster(&self) -> Vec<u8> {
        let mut b = vec![0; 24 + SLOTS];
        let Some(h) = self.shard.home() else { return b };
        let m = &h.map;
        let members: usize = m.groups.iter().map(|g| g.members.len()).sum();
        b[..4].copy_from_slice(&m.crc().to_le_bytes());
        b[4..6].copy_from_slice(&(m.groups.len() as u16).to_le_bytes());
        b[6..8].copy_from_slice(&h.group.to_le_bytes());
        b[8..16].copy_from_slice(&m.epoch.to_le_bytes());
        b[16..18].copy_from_slice(&(members as u16).to_le_bytes());
        b[24..].copy_from_slice(&m.group_of);
        for (i, g) in (0u16..).zip(&m.groups) {
            for of in &g.members {
                let mut host = [0; HOST];
                let n = of.host.len().min(HOST - 1);
                host[..n].copy_from_slice(&of.host.as_bytes()[..n]);
                b.extend(host);
                b.extend([of.client_port, g.shards, i, 0].iter().flat_map(|n| n.to_le_bytes()));
            }
        }
        b
    }

    fn overloaded(&self, to: Asker, kind: u8, id: ObjectId, out: &mut Vec<u8>) -> bool {
        self.refusal(to, Status::Overloaded, if kind == CREATE { ObjectId::NULL } else { id }, out)
    }

    fn refusal(&self, to: Asker, status: Status, id: ObjectId, out: &mut Vec<u8>) -> bool {
        self.answer(to, 0, status, 0, id, 0, &[], out)
    }

    fn frame_of(&self, to: Asker, status: Status, body: &[u8], out: &mut Vec<u8>) -> bool {
        self.answer(to, 0, status, 0, ObjectId::NULL, 0, body, out)
    }

    #[allow(clippy::too_many_arguments)]
    fn answer(
        &self,
        to: Asker,
        flags: u8,
        status: Status,
        app_code: u16,
        id: ObjectId,
        version: u64,
        body: &[u8],
        out: &mut Vec<u8>,
    ) -> bool {
        let mut h = [0; HEADER];
        h[..4].copy_from_slice(&((HEADER + body.len()) as u32).to_le_bytes());
        h[4] = RESP;
        if to.numbered && DROPS.load(Relaxed) {
            h[4] = LOST;
            DROPPED.fetch_add(1, Relaxed);
        }
        h[5] = flags | if to.forwarded { FORWARDED } else { 0 };
        h[6..8].copy_from_slice(&(status as u16).to_le_bytes());
        h[8..10].copy_from_slice(&app_code.to_le_bytes());
        h[10..12].copy_from_slice(&owner(id, self.shards).to_le_bytes());
        h[12..16].copy_from_slice(&self.shard.map_epoch().to_le_bytes());
        h[16..24].copy_from_slice(&to.req_id.to_le_bytes());
        h[24..40].copy_from_slice(&id.to_bytes());
        h[40..48].copy_from_slice(&version.to_le_bytes());
        out.extend_from_slice(&h);
        out.extend_from_slice(body);
        true
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::thread;

    use snc_core::account::{OP_GET_BALANCE, TYPE_ID, create_args};
    use snc_core::testdir::{TestDir, leases};

    use super::*;

    /// Shard 0 serves a client; the test plays shard 1.
    struct Two {
        _dir: TestDir,
        id: ObjectId,
        client: TcpStream,
        other: Worker<'static>,
        wakers: &'static [Waker],
    }

    impl Two {
        fn start(tag: &str, pending_budget: u64) -> Two {
            let dir = TestDir::new(tag);
            let (_, mut shards) =
                Shard::start(dir.path(), &leases(), &Default::default(), 2, |_| {}, |_| Box::new(|| {})).unwrap();
            let made = shards[0].create(TYPE_ID, &create_args(7, 1, b"a@b", b"n"));
            let id = shards[0].wait(made).id;
            let wakers: &'static [Waker] = vec![Waker::new().unwrap(), Waker::new().unwrap()].leak();
            let cfg = Config { mint_local: true, group_commit: Duration::ZERO, spin: false, pending_budget };
            let stop = Box::leak(Box::new(Stop::new(2)));
            let (mut both, _desks) = team(shards, wakers, stop, cfg);
            let other = both.pop().unwrap();
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
            client.set_nodelay(true).unwrap();
            let conns = Conns::new(listener, wakers[0].clone()).unwrap();
            let shard_0 = both.pop().unwrap();
            thread::spawn(move || shard_0.serve(conns));
            Two { _dir: dir, id, client, other, wakers }
        }

        /// One answered after another: shard 0 finished a turn in between.
        fn turn(&mut self) {
            let mut topology = [0u8; HEADER];
            topology[0] = HEADER as u8;
            topology[4] = TOPOLOGY;
            for _ in 0..2 {
                self.client.write_all(&topology).unwrap();
                self.client.read_exact(&mut [0; HEADER + 8 + 2 * SLOTS]).unwrap();
            }
        }
    }

    /// Shard 1 stops reading until shard 0 has more answers for it than the ring holds and nothing else to do. Taking
    /// them in tells shard 0 nothing, so it must not have gone to sleep on the rest.
    #[test]
    fn answers_that_found_the_ring_full_still_arrive() {
        let mut two = Two::start("ringfull", 1 << 20);
        let sent = RING + 10;
        for req_id in 0..sent as u64 {
            let to = Asker { shard: 1, to: To::Client(ConnId::default()), req_id, forwarded: true, numbered: false };
            let call =
                Call { kind: EXEC, id: two.id, op: OP_GET_BALANCE, opts: ExecOptions::default(), args: Vec::new() };
            let outbox = &mut two.other.state.requests.outbox;
            outbox.deliver(0, Msg::Run(vec![(to, call)]));
            assert!(!outbox.flush(|dst| two.wakers[dst].wake()));
            two.turn();
        }
        thread::sleep(Duration::from_millis(50));

        let mut got = Vec::new();
        let start = Instant::now();
        while got.len() < sent {
            assert!(start.elapsed() < Duration::from_secs(5), "{} of {sent} answers", got.len());
            two.other.inbox.drain(RING, |m| {
                let Msg::Answers(all) = m else { panic!("a request") };
                assert_eq!(all.to.len(), 1, "answers of two turns in one message");
                got.extend(all.each().map(|(_, f)| u64_at(f, 16)));
            });
        }
        assert!(got.into_iter().eq(0..sent as u64));
    }

    /// Requests refused because ring and overflow are full are not at the other shard, so they must not go on
    /// counting against the pending budget.
    #[test]
    fn requests_the_ring_refused_are_not_pending() {
        let held = 2 * RING;
        let mut two = Two::start("notpending", held as u64 + 1);
        let id = (0..).map(|n| ObjectId::new(1, n)).find(|&id| owner(id, 2) == 1).unwrap();
        let mut get = vec![0u8; HEADER];
        get[0] = HEADER as u8;
        get[4] = EXEC;
        get[8..12].copy_from_slice(&OP_GET_BALANCE.to_le_bytes());
        get[24..40].copy_from_slice(&id.to_bytes());
        let status = |c: &mut TcpStream| {
            let mut b = [0u8; HEADER];
            c.read_exact(&mut b).unwrap();
            u16::from_le_bytes([b[6], b[7]])
        };
        let overloaded = Status::Overloaded as u16;
        for _ in 0..held {
            two.client.write_all(&get).unwrap();
            two.turn();
        }
        for _ in 0..10 {
            two.client.write_all(&get).unwrap();
            assert_eq!(status(&mut two.client), overloaded);
        }
        // Nor is a lookup answered from this shard alone.
        let mut find = get.clone();
        find[0] += LOOKUP_PREFIX as u8;
        find[4] = INDEX;
        find[8..12].copy_from_slice(&snc_core::account::EMAIL_INDEX.to_le_bytes());
        find.extend([1, 0, 0, 0, 0, 0, 0, 0]);
        two.client.write_all(&find).unwrap();
        assert_eq!(status(&mut two.client), overloaded);
        let answer = |two: &mut Two, n: usize| {
            let (mut left, mut queued) = (n, false);
            while left > 0 || queued {
                let Two { other: Worker { inbox, state, .. }, wakers, .. } = two;
                inbox.drain(RING, |m| {
                    let Msg::Run(all) = m else { panic!("an answer") };
                    left -= all.len();
                    let mut a = Answers::default();
                    for (to, c) in all {
                        state.refusal(to, Status::NotFound, c.id, &mut a.frames);
                        a.to.push(to.to);
                    }
                    state.requests.outbox.deliver(0, Msg::Answers(a));
                });
                queued = state.requests.outbox.flush(|dst| wakers[dst].wake());
            }
            (0..n).filter(|_| status(&mut two.client) != overloaded).count()
        };
        assert_eq!(answer(&mut two, held), held);
        two.client.write_all(&get.repeat(held + 1)).unwrap();
        assert_eq!(answer(&mut two, held + 1), held + 1);
    }
}
