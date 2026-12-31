//! A standby takes its primary's place, and the failed node comes back as the standby.

mod common;

use std::fs;
use std::io::Write;
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread::{scope, sleep};
use std::time::{Duration, Instant};

use common::cxx::{Authority, cxx_bin};
use common::pair::*;
use common::wire::{ask, call, frame, try_resp};
use common::{Rng, seed};
use snc_core::account::*;
use snc_core::testdir::{TestDir, free_ports};
use snc_core::{ObjectId, Status};

const SEQUENCED: u8 = 4;
const OPEN: u8 = 7;
const START: i64 = 1_000_000;

/// Two nodes that have either role in turn, each its own engine.
struct Two {
    work: TestDir,
    auth: Authority,
    bins: [PathBuf; 2],
    /// How often each was started, if each start takes the other engine.
    changes: Option<[AtomicUsize; 2]>,
    /// Of each node: its clients' ports, its links' and its seeds'.
    ports: [[u16; 3]; 2],
}

impl Two {
    fn new(tag: &str, bins: [PathBuf; 2]) -> Two {
        let work = TestDir::new(tag);
        fs::create_dir_all(work.path()).unwrap();
        let auth = Authority::start(&cxx_bin(), &work.path().join("witness"));
        let ports = [0; 2].map(|_| [free_ports(SHARDS + 1), free_ports(SHARDS), free_ports(1)]);
        Two { work, auth, bins, changes: None, ports }
    }

    fn dir(&self, i: usize) -> PathBuf {
        self.work.path().join(["a", "b"][i])
    }

    fn start(&self, i: usize, flags: &[&str]) -> Node {
        self.start_with(i, &NEVER_ALONE, flags)
    }

    fn start_with(&self, i: usize, alone: &[&str], flags: &[&str]) -> Node {
        let ([port, _, seeds], to) = (self.ports[i], format!("127.0.0.1:{}", self.ports[1 - i][1]));
        let seeds = seeds.to_string();
        let all = [&["--replica-of", &to, "--seed-port", &seeds, "--checkpoint-s", "0.2"][..], alone, flags];
        let before = self.changes.as_ref().map_or(0, |n| n[i].fetch_add(1, Ordering::SeqCst));
        Node::spawn(&self.bins[(i + before) % 2], &self.dir(i), port, &self.auth, &all.concat(), &[]).up()
    }

    /// As the standby of the other one: on its own data, or without any.
    fn standby(&self, i: usize, seeded: bool, uuid: &str) -> Node {
        let (links, from) = (self.ports[i][1].to_string(), format!("127.0.0.1:{}", self.ports[1 - i][2]));
        let mut flags = vec!["--standby", &links, "--space-uuid", uuid];
        if seeded {
            let _ = fs::remove_dir_all(self.dir(i));
            flags.extend(["--seed-from", &from]);
        }
        self.start(i, &flags)
    }
}

fn admin(n: &Node, line: &str) -> String {
    ask(n.port + SHARDS, line)
}

fn health(n: &Node, key: &str) -> String {
    admin(n, "HEALTH").split_whitespace().find_map(|w| w.strip_prefix(key)).unwrap().into()
}

fn uuid(n: &Node) -> String {
    health(n, "uuid=")
}

fn term(n: &Node) -> u64 {
    health(n, "term=").parse().unwrap()
}

fn until(n: &Node, want: &str) {
    let start = Instant::now();
    while !n.status(want) {
        assert!(start.elapsed() < Duration::from_secs(20), "{want}: {} {}", admin(n, "STATUS"), n.log());
        sleep(Duration::from_millis(5));
    }
}

fn promote(n: &Node) {
    assert_eq!(admin(n, "PROMOTE").trim_end(), "OK");
    until(n, "role=p");
}

struct Lane {
    session: ObjectId,
    shard: usize,
    n: u64,
    /// What it asked last, until it is answered.
    asked: Option<Vec<u8>>,
}

/// Clients that each ask one numbered thing at a time, and ask it again until it is done.
struct Lanes {
    conns: Vec<TcpStream>,
    rng: Rng,
    accounts: Vec<(ObjectId, i64)>,
    lanes: Vec<Lane>,
}

impl Lanes {
    fn new(p: &Node, salt: u64) -> Lanes {
        let mut all = Lanes { conns: Vec::new(), rng: Rng(seed() ^ salt), accounts: Vec::new(), lanes: Vec::new() };
        all.to(p);
        for i in 0..40 {
            let shard = i % usize::from(SHARDS);
            let mut one = |f| {
                let r = call(&mut all.conns[shard], f);
                assert_eq!(r.status, Status::Ok as u16);
                r.id
            };
            let args = create_args(START, 1, format!("{i}@x").as_bytes(), b"n");
            all.accounts.push((one(frame(2, 0, TYPE_ID, 0, ObjectId::NULL, 0, &args)), START));
            let session = one(frame(7, 0, 0, 0, ObjectId::NULL, 0, &[]));
            all.lanes.push(Lane { session, shard, n: 0, asked: None });
        }
        all
    }

    fn to(&mut self, p: &Node) {
        self.conns = (0..SHARDS).map(|s| TcpStream::connect(("127.0.0.1", p.port + s)).unwrap()).collect();
        self.conns.iter().for_each(|c| c.set_read_timeout(Some(Duration::from_secs(10))).unwrap());
    }

    /// Whether every lane was answered; else the node is gone.
    fn round(&mut self) -> bool {
        for i in 0..self.lanes.len() {
            let l = &mut self.lanes[i];
            if l.asked.is_some() {
                continue;
            }
            // Its own shard's.
            let mine = 2 * self.rng.below(self.accounts.len() as u64 / 2) as usize + l.shard;
            let other = self.rng.below(self.accounts.len() as u64) as usize;
            let cents = 1 + self.rng.below(50) as i64;
            let to = self.accounts[mine].0;
            let (op, args) = if mine != other && self.rng.chance(70) {
                self.accounts[mine].1 -= cents;
                self.accounts[other].1 += cents;
                (OP_TRANSFER, [&self.accounts[other].0.to_bytes()[..], &amount_args(cents, 1)].concat())
            } else {
                self.accounts[mine].1 += cents;
                (OP_DEPOSIT, amount_args(cents, 1).to_vec())
            };
            l.n += 1;
            let args = [&l.session.to_bytes()[..], &l.n.to_le_bytes(), &args].concat();
            l.asked = Some(frame(1, SEQUENCED, op, i as u64, to, 0, &args));
        }
        let asked = |l: &Lane, s: usize| l.shard == s && l.asked.is_some();
        for (s, c) in self.conns.iter_mut().enumerate() {
            let all: Vec<u8> =
                self.lanes.iter().filter(|l| asked(l, s)).flat_map(|l| l.asked.clone().unwrap()).collect();
            if c.write_all(&all).is_err() {
                return false;
            }
        }
        for s in 0..self.conns.len() {
            for _ in 0..self.lanes.iter().filter(|l| asked(l, s)).count() {
                let Ok(r) = try_resp(&mut self.conns[s]) else { return false };
                // Else it is asked again.
                if ![Status::Overloaded as u16, Status::Fenced as u16].contains(&r.status) {
                    assert_eq!(r.status, Status::Ok as u16, "{r:?}");
                    self.lanes[r.req_id as usize].asked = None;
                }
            }
        }
        true
    }

    fn quiet(&mut self) {
        while self.lanes.iter().any(|l| l.asked.is_some()) {
            assert!(self.round());
        }
    }

    fn check(&self, p: &Node) {
        check(p, &self.accounts);
    }
}

/// Once no transfer is open, each account has what was asked for, once.
fn check(p: &Node, accounts: &[(ObjectId, i64)]) {
    let start = Instant::now();
    while !admin(p, "AUDIT").trim_end().ends_with(" 0 1 0 0") {
        assert!(start.elapsed() < Duration::from_secs(20), "{}", admin(p, "AUDIT"));
        sleep(Duration::from_millis(10));
    }
    let mut on = TcpStream::connect(("127.0.0.1", p.port)).unwrap();
    for (id, cents) in accounts {
        let r = call(&mut on, frame(1, 0, OP_GET_BALANCE, 0, *id, 0, &[]));
        assert_eq!((r.status, &r.body[..8]), (Status::Ok as u16, &cents.to_le_bytes()[..]), "{id:?}");
    }
}

/// The primary is killed under load and its standby promoted, again and again. A failed node returns on its own data when
/// it has nothing that the new primary lacks, else it is seeded. In one pair a node changes its engine at every start. SNC_ROUNDS: how often.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn each_takeover_keeps_every_balance() {
    let rounds = std::env::var("SNC_ROUNDS").map_or(6, |n| n.parse().unwrap());
    let one = |tag: &str, bins: [PathBuf; 2], change: bool| {
        let mut all = Two::new(tag, bins);
        all.changes = change.then(Default::default);
        let mut p = all.start(0, &[]);
        let id = uuid(&p);
        let mut s = all.standby(1, true, &id);
        until(&p, "achievable=ha");
        let mut c = Lanes::new(&p, id.len() as u64 + tag.len() as u64);
        let (mut before, mut killed) = (0, 0);
        for round in 0..rounds {
            let quiet = round % 2 == 0;
            let running = Duration::from_millis(200 + c.rng.below(400));
            until(&p, "achievable=ha");
            if quiet {
                let start = Instant::now();
                while start.elapsed() < running {
                    assert!(c.round());
                }
                c.quiet();
                c.check(&p);
                sleep(Duration::from_millis(300));
                p.kill();
            } else {
                scope(|t| {
                    t.spawn(|| {
                        sleep(running);
                        p.kill();
                    });
                    while c.round() {}
                });
            }
            if c.rng.chance(50) {
                // It dies while it takes over.
                assert_eq!(admin(&s, "PROMOTE").trim_end(), "OK");
                sleep(Duration::from_millis(c.rng.below(1200)));
                s.kill();
                killed += 1;
                let i = (round + 1) % 2;
                let done = fs::read_to_string(s.dir.join("role")).unwrap().starts_with("primary");
                s = if done { all.start(i, &[]) } else { all.standby(i, false, &id) };
            }
            if !s.status("role=p") {
                promote(&s);
            }
            let now = term(&s);
            assert!(now == before + 1 || now == before + 2, "{before} {now}");
            before = now;
            std::mem::swap(&mut p, &mut s);
            // It waits for a standby of its own.
            s = all.standby(round % 2, !quiet, &id);
            c.to(&p);
            c.quiet();
            c.check(&p);
            until(&s, &format!("term={now}"));
        }
        println!("{tag}: {rounds} takeovers, {killed} of them cut short once");
    };
    scope(|t| {
        t.spawn(|| one("take-cr", [cxx_bin(), rust_bin()], false));
        t.spawn(|| one("take-rr", [rust_bin(), rust_bin()], false));
        t.spawn(|| one("take-changes", [cxx_bin(), rust_bin()], true)); // from C++ to Rust and back, under way
    });
}

/// A primary that hung while its standby took over acknowledges nothing more. (Without witnesses a read may still show what
/// it has, until the new primary tells it: as in C++, docs/REPLICATION.md.)
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn a_primary_that_was_away_acknowledges_nothing_after_a_takeover() {
    for bins in [[rust_bin(), rust_bin()], [cxx_bin(), rust_bin()], [rust_bin(), cxx_bin()]] {
        let all = Two::new("take-away", bins);
        let old = all.start(0, &[]);
        let id = uuid(&old);
        let new = all.standby(1, true, &id);
        until(&old, "achievable=ha");
        let mut c = Lanes::new(&old, 0);
        assert!(c.round());
        c.quiet();
        c.check(&old);
        let mut late = TcpStream::connect(("127.0.0.1", old.port)).unwrap();
        signal(&old, "-STOP");
        let what = frame(1, 0, OP_DEPOSIT, 0, c.accounts[0].0, 0, &amount_args(1, 1));
        late.write_all(&what).unwrap();
        promote(&new);
        signal(&old, "-CONT");
        late.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        for _ in 0..20 {
            let r = try_resp(&mut late)
                .unwrap_or_else(|e| panic!("{e} {}\n{}\n{}", old.log(), new.log(), admin(&old, "STATUS")));
            assert_ne!(r.status, Status::Ok as u16);
            late.write_all(&what).unwrap();
            sleep(Duration::from_millis(20));
        }
        until(&old, "role=f");
        drop(old);
        let _s = all.standby(0, true, &id);
        c.to(&new);
        c.check(&new);
    }
}

/// A standby with leave from its primary shows every write that this one has acknowledged, and nothing without it. The
/// primary goes on alone only once that leave is over.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn a_standby_serves_reads_only_while_its_primary_waits_for_it() {
    for bins in [[rust_bin(), rust_bin()], [cxx_bin(), rust_bin()], [rust_bin(), cxx_bin()]] {
        let all = Two::new("take-reads", bins);
        let p = all.start_with(0, &ALONE, &[]);
        let id = uuid(&p);
        let (links, from) = (all.ports[1][1].to_string(), format!("127.0.0.1:{}", all.ports[0][2]));
        let flags = ["--standby", &links, "--space-uuid", &id, "--seed-from", &from, "--standby-reads", "2000"];
        let s = all.start(1, &flags);
        until(&p, "achievable=ha");
        let mut c = Lanes::new(&p, 1);
        let on =
            |shard: u16, f: Vec<u8>| call(&mut TcpStream::connect(("127.0.0.1", s.port + shard)).unwrap(), f).status;
        let read = |id| frame(1, 0, OP_GET_BALANCE, 0, id, 0, &[]);
        let ids = [c.accounts[0].0, c.accounts[1].0];
        let shows = || {
            let start = Instant::now();
            while ids.iter().any(|&id| on(0, read(id)) != Status::Ok as u16) {
                assert!(start.elapsed() < Duration::from_secs(20), "{}", s.log());
            }
        };
        shows();
        let mut conns = (0..SHARDS).map(|i| TcpStream::connect(("127.0.0.1", s.port + i)).unwrap()).collect::<Vec<_>>();
        for i in 0..500 {
            // Its own shard's and the other's.
            let (to, at) = (c.accounts[i % 4].0, i / 4 % 2);
            let r = call(&mut c.conns[0], frame(1, 0, OP_DEPOSIT, 0, to, 0, &amount_args(1, 1)));
            assert_eq!(r.status, Status::Ok as u16);
            c.accounts[i % 4].1 += 1;
            let mut r = call(&mut conns[at], read(to));
            // A disk that takes 300 ms ends the link, and the leave with it.
            while r.status == Status::Stale as u16 && p.log().contains("treating it as down") {
                shows();
                r = call(&mut conns[at], read(to));
            }
            assert_eq!(r.status, Status::Ok as u16, "{i}");
            assert_eq!(&r.body[..8], &c.accounts[i % 4].1.to_le_bytes(), "{i}");
        }
        let (id, none) = (c.accounts[0].0, ObjectId::NULL);
        let lookup = [&8u64.to_le_bytes()[..], b"0@x"].concat();
        for (i, f) in [
            frame(1, 0, OP_DEPOSIT, 0, id, 0, &amount_args(1, 1)),
            frame(1, 0, 99, 0, id, 0, &[]),
            frame(2, 0, TYPE_ID, 0, none, 0, &create_args(1, 1, b"a@b", b"n")),
            frame(3, 0, 0, 0, id, 0, &[]),
            frame(6, 0, EMAIL_INDEX, 0, none, 0, &lookup),
            frame(7, 0, 0, 0, none, 0, &[]),
        ]
        .into_iter()
        .enumerate()
        {
            for shard in 0..SHARDS {
                assert_eq!(on(shard, f.clone()), Status::Standby as u16, "{i} {shard}");
            }
        }
        shows();
        // It hangs with a leave of 2 s: the primary would go on alone after 300 ms.
        signal(&s, "-STOP");
        let gone = Instant::now();
        c.conns[0].write_all(&frame(1, 0, OP_DEPOSIT, 0, id, 0, &amount_args(1, 1))).unwrap();
        until(&p, "live=0");
        until(&p, "blocked=2");
        assert_eq!(try_resp(&mut c.conns[0]).unwrap().status, Status::Ok as u16);
        assert!(gone.elapsed() >= Duration::from_millis(1400), "{:?}", gone.elapsed());
        until(&p, "degraded=2");
        assert!(p.status("blocked=0"));
        signal(&s, "-CONT");
        let r = call(&mut conns[0], read(id));
        assert!(r.status == Status::Stale as u16 || r.body[..8] == (c.accounts[0].1 + 1).to_le_bytes(), "{r:?}");
        c.accounts[0].1 += 1;
        until(&p, "achievable=ha");
        let start = Instant::now();
        while on(1, read(id)) != Status::Ok as u16 {
            assert!(start.elapsed() < Duration::from_secs(10), "{}", s.log());
        }
        // Without its primary it has no leave.
        drop(p);
        let start = Instant::now();
        while on(1, read(id)) == Status::Ok as u16 {
            assert!(start.elapsed() < Duration::from_millis(2500));
        }
        assert_eq!(on(1, read(id)), Status::Stale as u16);
        promote(&s);
        let r = call(&mut conns[0], read(id));
        assert_eq!((r.status, &r.body[..8]), (Status::Ok as u16, &c.accounts[0].1.to_le_bytes()[..]));
    }
}

/// An asynchronous primary has writes acknowledged that its standby lacks, so that one answers no read.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn a_primary_that_does_not_wait_lets_its_standby_serve_no_reads() {
    for bins in [[rust_bin(), cxx_bin()], [cxx_bin(), rust_bin()], [rust_bin(), rust_bin()]] {
        let all = Two::new("take-async", bins);
        let p = all.start_with(0, &["--async-replica", "--accept-acked-write-loss"], &[]);
        let id = uuid(&p);
        let (links, from) = (all.ports[1][1].to_string(), format!("127.0.0.1:{}", all.ports[0][2]));
        let flags = ["--standby", &links, "--space-uuid", &id, "--seed-from", &from, "--standby-reads", "2000"];
        let s = all.start(1, &flags);
        until(&p, "live=2");
        let mut c = Lanes::new(&p, 1);
        let start = Instant::now();
        let mut there = TcpStream::connect(("127.0.0.1", s.port)).unwrap();
        while start.elapsed() < Duration::from_secs(1) {
            call(&mut c.conns[0], frame(1, 0, OP_DEPOSIT, 0, c.accounts[0].0, 0, &amount_args(1, 1)));
            let r = call(&mut there, frame(1, 0, OP_GET_BALANCE, 0, c.accounts[0].0, 0, &[]));
            assert_eq!(r.status, Status::Stale as u16);
        }
    }
}

/// However long nobody used a session, its client has the whole time to live to come back to a new primary.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn a_takeover_ends_no_session_early() {
    for bins in [[rust_bin(), cxx_bin()], [cxx_bin(), rust_bin()]] {
        let all = Two::new("take-ttl", bins);
        let p = all.start(0, &[]);
        let (links, from) = (all.ports[1][1].to_string(), format!("127.0.0.1:{}", all.ports[0][2]));
        let id = uuid(&p);
        let flags = ["--standby", &links, "--space-uuid", &id, "--seed-from", &from, "--session-ttl-s", "2"];
        let s = all.start_with(1, &["--replica-timeout-ms", "300", "--accept-acked-write-loss"], &flags);
        until(&p, "live=2");
        let mut c = TcpStream::connect(("127.0.0.1", p.port)).unwrap();
        let session = call(&mut c, frame(OPEN, 0, 0, 0, ObjectId::NULL, 0, &[])).id;
        sleep(Duration::from_millis(2500));
        drop(p);
        let start = Instant::now();
        promote(&s);
        let mut c = TcpStream::connect(("127.0.0.1", s.port)).unwrap();
        // A read of the session itself: of the wrong type while it is there.
        while call(&mut c, frame(1, 0, OP_GET, 0, session, 0, &[])).status == Status::TypeMismatch as u16 {
            assert!(start.elapsed() < Duration::from_secs(10), "never");
            sleep(Duration::from_millis(10));
        }
        assert!(start.elapsed() > Duration::from_secs(2), "after {:?}", start.elapsed());
    }
}

/// Killed before any write of its promotion, a standby starts as one again, and the next promotion keeps everything.
#[cfg(feature = "faults")]
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn killed_at_any_step_of_a_promotion_it_is_promoted_later() {
    let all = Two::new("take-kill", [rust_bin(), rust_bin()]);
    let p = all.start(0, &[]);
    let id = uuid(&p);
    let s = all.standby(1, true, &id);
    until(&p, "achievable=ha");
    let mut c = Lanes::new(&p, 2);
    (0..20).for_each(|_| assert!(c.round()));
    c.quiet();
    c.check(&p);
    drop((p, s));
    let base = all.dir(1);
    let one = |point: &str| {
        let mut killed = 0;
        for n in 1.. {
            let dir = all.work.path().join(format!("{point}-{n}"));
            assert!(std::process::Command::new("cp").arg("-r").args([&base, &dir]).status().unwrap().success());
            let (port, links) = (free_ports(SHARDS + 1), free_ports(SHARDS).to_string());
            let start = |env: &[(&str, String)]| {
                Node::spawn(&rust_bin(), &dir, port, &all.auth, &["--standby", &links, "--space-uuid", &id], env)
            };
            let mut s = start(&[("SNC_FAULT", format!("{point}:{n}:kill"))]);
            while !s.gone() && !s.answers() {
                sleep(Duration::from_millis(5));
            }
            let started = !s.gone();
            if started {
                assert_eq!(admin(&s, "PROMOTE").trim_end(), "OK");
                while !s.gone() && !s.log().contains("promoted to primary") {
                    sleep(Duration::from_millis(5));
                }
                if !s.gone() {
                    break; // it has no such step
                }
                killed += 1;
            }
            let s = start(&[]).up();
            let was = term(&s);
            assert!(s.status("role=s") && was <= 1);
            assert_eq!(admin(&s, "PROMOTE").trim_end(), "OK");
            until(&s, "role=n");
            assert_eq!(term(&s), was + 1);
            check(&s, &c.accounts);
            println!(
                "{point} {n}: killed {}, at term {was} after",
                if started { "in the promotion" } else { "before" }
            );
            drop(s);
            let _ = fs::remove_dir_all(&dir);
        }
        killed
    };
    scope(|t| {
        let all = ["sb-write", "file-write", "file-rename"].map(|p| {
            (
                p,
                t.spawn({
                    let one = &one;
                    move || one(p)
                }),
            )
        });
        for (point, killed) in all {
            assert!(killed.join().unwrap() > 0, "{point}");
        }
    });
}
