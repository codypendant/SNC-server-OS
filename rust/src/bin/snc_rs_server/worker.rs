//! One shard's thread: its clients, its objects, and the requests that belong to other shards.

use std::io;
use std::time::{Duration, Instant};

use snc_core::conn::{ConnId, Conns, HEADER, Waker};
use snc_core::ring::{Inbox, Requests, mesh};
use snc_core::{Durability, ExecOptions, ObjectId, Pending, SLOTS, Shard, Status, owner};

/// `snc_server`'s: slots of a ring, and as many messages behind it. A turn takes `TURN` of each ring.
const RING: usize = 1024;
const TURN: usize = 32;
const IDLE_SPIN: Duration = Duration::from_micros(50);
const MAP_EPOCH: u32 = 1;

const EXEC: u8 = 1;
const CREATE: u8 = 2;
const DELETE: u8 = 3;
const TOPOLOGY: u8 = 4;
const CLUSTER: u8 = 5;
const INDEX: u8 = 6;
const RESP: u8 = 16;
const ALLOW_UNDURABLE: u8 = 1;
const APPLIED: u8 = 2;
const SEQUENCED: u8 = 4;
const DURABLE: u8 = 1;
const FORWARDED: u8 = 2;

/// Where an answer goes.
#[derive(Clone, Copy)]
struct Asker {
    shard: u16,
    conn: ConnId,
    req_id: u64,
    /// The client could have asked the owner itself.
    forwarded: bool,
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
    /// Finished frames for the receiver's clients.
    Answers(Vec<(ConnId, Vec<u8>)>),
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

pub struct Worker<'a> {
    inbox: Inbox<Msg>,
    state: State,
    wakers: &'a [Waker],
    cfg: Config,
}

struct State {
    id: u16,
    shards: u16,
    shard: Shard,
    mint_local: bool,
    pending_budget: u64,
    /// Requests at other shards.
    pending: u64,
    requests: Requests<Request, Msg>,
    /// Answers waiting for the WAL; admission bounds them.
    waiting: Vec<(Asker, Pending)>,
    /// Answers to send to each shard at the end of the turn.
    answers: Vec<Vec<(ConnId, Vec<u8>)>>,
}

pub fn team(shards: Vec<Shard>, wakers: &[Waker], cfg: Config) -> impl Iterator<Item = Worker<'_>> {
    let n = shards.len();
    mesh(n, RING, RING).into_iter().zip(shards).zip(0..).map(move |((port, shard), id)| Worker {
        inbox: port.inbox,
        state: State {
            id,
            shards: n as u16,
            shard,
            mint_local: cfg.mint_local,
            pending_budget: cfg.pending_budget,
            pending: 0,
            requests: Requests::new(port.outbox),
            waiting: Vec::new(),
            answers: (0..n).map(|_| Vec::new()).collect(),
        },
        wakers,
        cfg,
    })
}

impl Worker<'_> {
    /// Runs what arrived and answers what is durable; the WAL is synced on its own thread meanwhile. Idle, it polls
    /// for `IDLE_SPIN` before it sleeps.
    pub fn serve(self, mut conns: Conns) -> io::Result<()> {
        let Worker { mut inbox, state: mut s, wakers, cfg } = self;
        let mut idle: Option<Instant> = None;
        let mut queued = false;
        let mut answered = s.shard.durable_lsn();
        loop {
            let sleep = !cfg.spin
                && !queued
                && !s.shard.gathering()
                && idle.is_some_and(|t| t.elapsed() >= IDLE_SPIN)
                && inbox.going_to_sleep();
            let wait = if sleep { None } else { Some(Duration::ZERO) };
            let mut did = conns.poll(wait, |c, f| s.frame(c, f))?;
            if sleep {
                inbox.woke();
            }
            did |= inbox.drain(TURN, |m| match m {
                Msg::Run(all) => {
                    for (to, call) in all {
                        if let Some(f) = s.run(to, &call) {
                            s.answers[usize::from(to.shard)].push((to.conn, f));
                        }
                    }
                }
                Msg::Answers(all) => {
                    s.pending -= all.len() as u64;
                    all.iter().for_each(|(c, f)| conns.respond(*c, f));
                }
            });
            s.shard.poll_commit(cfg.group_commit);
            if s.shard.durable_lsn() != answered {
                answered = s.shard.durable_lsn();
                did = true;
                for (to, p) in std::mem::take(&mut s.waiting) {
                    match s.settle(to, p) {
                        Some(f) if to.shard == s.id => conns.respond(to.conn, &f),
                        Some(f) => s.answers[usize::from(to.shard)].push((to.conn, f)),
                        None => {}
                    }
                }
            }
            did |= conns.flush(|c, f| s.frame(c, f));
            for (to, call) in s.requests.end_turn() {
                s.pending -= 1;
                conns.respond(to.conn, &s.overloaded(to, call.kind, call.id));
                did = true;
            }
            for (dst, all) in s.answers.iter_mut().enumerate().filter(|(_, all)| !all.is_empty()) {
                s.requests.outbox.deliver(dst, Msg::Answers(std::mem::take(all)));
            }
            queued = s.requests.outbox.flush(|dst| wakers[dst].wake());
            if did {
                idle = None;
            } else {
                idle.get_or_insert_with(Instant::now);
                std::hint::spin_loop();
            }
        }
    }
}

fn u32_at(f: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(f[at..at + 4].try_into().unwrap())
}

fn u64_at(f: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(f[at..at + 8].try_into().unwrap())
}

impl State {
    /// A client's request: its answer, or None when that comes later.
    fn frame(&mut self, conn: ConnId, f: &[u8]) -> Option<Vec<u8>> {
        let (kind, flags, target) = (f[4], f[5], ObjectId::from_bytes(&f[24..40]));
        let mut to = Asker { shard: self.id, conn, req_id: u64_at(f, 16), forwarded: false };
        match kind {
            TOPOLOGY => return Some(self.frame_of(to, Status::Ok, &self.topology())),
            CLUSTER => return Some(self.frame_of(to, Status::Ok, &[0; 24 + SLOTS])),
            INDEX => return Some(self.refusal(to, Status::BadArgs, ObjectId::NULL)),
            _ if flags & SEQUENCED != 0 => return Some(self.refusal(to, Status::BadArgs, ObjectId::NULL)),
            _ => {}
        }
        let near = kind == CREATE && !target.is_null();
        to.forwarded = (kind != CREATE || near) && !self.shard.owns(target);
        let id = match kind {
            EXEC | DELETE => target,
            CREATE if near => self.shard.mint(|_, id| id.slot() == target.slot()),
            CREATE if self.mint_local => self.shard.mint(Shard::owns),
            CREATE => self.shard.mint(|_, _| true),
            _ => return Some(self.refusal(to, Status::BadArgs, target)),
        };
        let opts = ExecOptions {
            expected_version: u64_at(f, 40),
            durability: if flags & APPLIED != 0 { Durability::Applied } else { Durability::Durable },
            allow_undurable: flags & ALLOW_UNDURABLE != 0,
        };
        let call = Call { kind, id, op: u32_at(f, 8), opts, args: &f[HEADER..] };
        if self.shard.owns(id) {
            return self.run(to, &call);
        }
        if self.pending >= self.pending_budget {
            return Some(self.overloaded(to, kind, id));
        }
        self.pending += 1;
        let call = Call { kind, id, op: call.op, opts, args: call.args.to_vec() };
        self.requests.batch(self.shard.owner(id).into(), (to, call));
        None
    }

    /// Runs a call on an object of this shard: its answer, or None if it waits for the WAL.
    fn run<A: AsRef<[u8]>>(&mut self, to: Asker, c: &Call<A>) -> Option<Vec<u8>> {
        let p = match c.kind {
            EXEC => self.shard.execute(c.id, c.op, c.args.as_ref(), c.opts),
            CREATE => self.shard.create_as(c.id, c.op, c.args.as_ref()),
            DELETE => self.shard.delete(c.id, c.opts),
            _ => unreachable!("checked where it arrived"),
        };
        self.settle(to, p)
    }

    /// The answer if it is durable; else it waits.
    fn settle(&mut self, to: Asker, p: Pending) -> Option<Vec<u8>> {
        match self.shard.ready(p) {
            Ok(r) => {
                let flags = if r.durable { DURABLE } else { 0 };
                let mut h = self.header(to, flags, r.status, r.app_code, r.id, r.version, r.result.len());
                h.extend_from_slice(&r.result);
                Some(h)
            }
            Err(p) => {
                self.waiting.push((to, p));
                None
            }
        }
    }

    fn topology(&self) -> Vec<u8> {
        let mut b = MAP_EPOCH.to_le_bytes().to_vec();
        b.extend_from_slice(&self.shards.to_le_bytes());
        b.extend_from_slice(&[0; 2]);
        b.extend((0..SLOTS as u16).flat_map(|slot| (slot % self.shards).to_le_bytes()));
        b
    }

    fn overloaded(&self, to: Asker, kind: u8, id: ObjectId) -> Vec<u8> {
        self.refusal(to, Status::Overloaded, if kind == CREATE { ObjectId::NULL } else { id })
    }

    fn refusal(&self, to: Asker, status: Status, id: ObjectId) -> Vec<u8> {
        self.header(to, 0, status, 0, id, 0, 0)
    }

    fn frame_of(&self, to: Asker, status: Status, body: &[u8]) -> Vec<u8> {
        let mut h = self.header(to, 0, status, 0, ObjectId::NULL, 0, body.len());
        h.extend_from_slice(body);
        h
    }

    #[allow(clippy::too_many_arguments)]
    fn header(
        &self,
        to: Asker,
        flags: u8,
        status: Status,
        app_code: u16,
        id: ObjectId,
        version: u64,
        body: usize,
    ) -> Vec<u8> {
        let mut h = Vec::with_capacity(HEADER + body);
        h.extend_from_slice(&((HEADER + body) as u32).to_le_bytes());
        h.extend_from_slice(&[RESP, flags | if to.forwarded { FORWARDED } else { 0 }]);
        h.extend_from_slice(&(status as u16).to_le_bytes());
        h.extend_from_slice(&app_code.to_le_bytes());
        h.extend_from_slice(&owner(id, self.shards).to_le_bytes());
        h.extend_from_slice(&MAP_EPOCH.to_le_bytes());
        h.extend_from_slice(&to.req_id.to_le_bytes());
        h.extend_from_slice(&id.to_bytes());
        h.extend_from_slice(&version.to_le_bytes());
        h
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
            let mut shards =
                Shard::start(dir.path(), &leases(), &Default::default(), 2, |_| {}, |_| Box::new(|| {})).unwrap();
            let made = shards[0].create(TYPE_ID, &create_args(7, 1, b"a@b", b"n"));
            let id = shards[0].wait(made).id;
            let wakers: &'static [Waker] = vec![Waker::new().unwrap(), Waker::new().unwrap()].leak();
            let cfg = Config { mint_local: true, group_commit: Duration::ZERO, spin: false, pending_budget };
            let mut both: Vec<Worker> = team(shards, wakers, cfg).collect();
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
            let to = Asker { shard: 1, conn: ConnId::default(), req_id, forwarded: true };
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
                assert_eq!(all.len(), 1, "answers of two turns in one message");
                got.extend(all.iter().map(|(_, f)| u64_at(f, 16)));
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
        let answer = |two: &mut Two, n: usize| {
            let (mut left, mut queued) = (n, false);
            while left > 0 || queued {
                let Two { other: Worker { inbox, state, .. }, wakers, .. } = two;
                inbox.drain(RING, |m| {
                    let Msg::Run(all) = m else { panic!("an answer") };
                    left -= all.len();
                    let all = all.iter().map(|(to, c)| (to.conn, state.refusal(*to, Status::NotFound, c.id))).collect();
                    state.requests.outbox.deliver(0, Msg::Answers(all));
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
