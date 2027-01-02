//! A Rust primary with a standby of either engine (docs/RUST_STAGE4_DESIGN.md, slice A2). What a standby made of bytes
//! can do to either engine's primary is in tests/test_primary_link.py.

mod common;

use std::fs;
use std::io::{ErrorKind, Write};
use std::net::TcpStream;
use std::thread::sleep;
use std::time::{Duration, Instant};

use common::cxx::cxx_bin;
use common::pair::*;
use common::wire::{Resp, ask, call, frame, read_resp};
use snc_core::account::*;
use snc_core::wal::RecType;
use snc_core::{ObjectId, Status, owner};

const DURABLE: u8 = 1;
const ALLOW_UNDURABLE: u8 = 1;
const APPLIED: u8 = 2;
const SEQUENCED: u8 = 4;

/// Each engine in turn as the standby on one directory, each killed under writes.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn its_standby_holds_its_log_record_for_record() {
    let pair = Pair::new("pr-log", rust_bin());
    let p = pair.primary(&ALONE);
    let mut c = Client::new(&p);
    c.burst(3000);
    for bin in [cxx_bin(), rust_bin(), cxx_bin(), rust_bin()] {
        let s = pair.standby(&bin, &[], &[]).up();
        for _ in 0..20 {
            c.burst(200);
        }
        settled(&p, &s);
        c.burst(500);
        drop(s);
        c.burst(500);
        let (of_p, of_s) = (logs(&p.dir).unwrap(), logs(&pair.work.path().join("s")).unwrap());
        for (all, some) in of_p.iter().zip(of_s) {
            assert!(all.starts_with(&some));
        }
    }
    let s = pair.standby(&rust_bin(), &[], &[]).up();
    settled(&p, &s);
    let (dp, ds) = (p.dir.clone(), s.dir.clone());
    drop((p, s));
    assert_eq!(objects(&dp), objects(&ds));
}

/// A request on a connection of its own.
struct Asked {
    what: &'static str,
    conn: TcpStream,
}

impl Asked {
    /// Sent to `shard`, which has run it when this returns.
    fn to(p: &Node, shard: u16, what: &'static str, f: Vec<u8>) -> Asked {
        let mut conn = TcpStream::connect(("127.0.0.1", p.port + shard)).unwrap();
        conn.write_all(&f).unwrap();
        sleep(Duration::from_millis(20));
        Asked { what, conn }
    }

    fn waits(&self) -> bool {
        self.conn.set_nonblocking(true).unwrap();
        let r = self.conn.peek(&mut [0]);
        self.conn.set_nonblocking(false).unwrap();
        matches!(r, Err(e) if e.kind() == ErrorKind::WouldBlock)
    }

    fn answer(&mut self) -> Resp {
        self.conn.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        read_resp(&mut self.conn)
    }
}

fn numbered(session: ObjectId, n: u64, args: &[u8]) -> Vec<u8> {
    [&session.to_bytes()[..], &n.to_le_bytes(), args].concat()
}

fn lookup(email: &[u8]) -> Vec<u8> {
    frame(6, 0, EMAIL_INDEX, 0, ObjectId::NULL, 0, &[&8u64.to_le_bytes()[..], email].concat())
}

/// Everything that can show a write, while the standby gets nothing: the write's own answer, a reader, a refusal that
/// rests on it, a lookup, a resend, a delete, and what another shard does because of it.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn nothing_shows_a_write_that_the_standby_lacks() {
    for standby in [cxx_bin(), rust_bin()] {
        let pair = Pair::new("pr-lacks", rust_bin());
        let p = pair.primary(&[&NEVER_ALONE[..], &["--debug-admin"]].concat());
        let s = pair.standby(&standby, &[], &[]).up();
        let mut c = Client::new(&p);
        let create =
            |cents, email: &[u8]| frame(2, 0, TYPE_ID, 0, ObjectId::NULL, 0, &create_args(cents, 1, email, b"n"));
        let on = |c: &mut Client, shard, cents, email| {
            // Minted where the request arrives.
            let id = c.one(shard, create(cents, email));
            assert_eq!(owner(id, SHARDS), shard);
            id
        };
        let (a, b) = (on(&mut c, 0, 100, b"a@b"), on(&mut c, 1, 100, b"a@b"));
        let (gone, still) = (on(&mut c, 0, 0, b"gone"), on(&mut c, 0, 0, b"a@b"));
        let ((session, _), one) = (c.sessions[0], amount_args(1, 1));
        settled(&p, &s);
        let admin = p.port + SHARDS;
        assert_eq!(ask(admin, "DEBUG REPL-PAUSE 1").trim(), "OK");

        let exec = |flags, op, id, expected, args: &[u8]| frame(1, flags, op, 0, id, expected, args);
        let ask0 = |what, f| Asked::to(&p, 0, what, f);
        let deposit = numbered(session, 1, &one);
        let version = {
            let mut now = ask0("applied", exec(APPLIED, OP_DEPOSIT, a, 0, &one));
            assert!(!now.waits());
            let r = now.answer();
            assert_eq!((r.status, r.flags), (Status::Ok as u16, 0));
            r.version
        };
        let get = || exec(ALLOW_UNDURABLE, OP_GET_BALANCE, a, 0, &[]);
        let mut now = ask0("a reader that allows it", get());
        assert!(!now.waits());
        assert_eq!(now.answer().flags, 0);
        let mut now = ask0("a reader of another account", exec(0, OP_GET_BALANCE, still, 0, &[]));
        assert!(!now.waits());
        assert_eq!(now.answer().flags, DURABLE);

        let (ok, conflict) = (Status::Ok, Status::VersionConflict);
        let mut all = [
            (ok, ask0("reader", exec(0, OP_GET_BALANCE, a, 0, &[]))),
            (conflict, ask0("version", exec(0, OP_DEPOSIT, a, version + 7, &one))),
            (Status::App, ask0("too much", exec(0, OP_WITHDRAW, a, 0, &amount_args(1 << 40, 1)))),
            (ok, ask0("deposit", exec(0, OP_DEPOSIT, a, 0, &one))),
            (ok, ask0("numbered", exec(SEQUENCED, OP_DEPOSIT, a, 0, &deposit))),
            (ok, ask0("again", exec(SEQUENCED, OP_DEPOSIT, a, 0, &deposit))),
            (ok, ask0("transfer", exec(0, OP_TRANSFER, a, 0, &[&b.to_bytes()[..], &one].concat()))),
            (ok, ask0("create", create(0, b"new@b"))),
            (ok, ask0("lookup", lookup(b"new@b"))),
            (ok, Asked::to(&p, 1, "lookup from the other shard", lookup(b"new@b"))),
            (ok, ask0("session", frame(7, 0, 0, 0, ObjectId::NULL, 0, &[]))),
            (ok, ask0("delete", frame(3, 0, 0, 0, gone, 0, &[]))),
            (ok, ask0("lookup of the deleted", lookup(b"gone"))),
            (Status::NotFound, ask0("reader of the deleted", exec(0, OP_GET_BALANCE, gone, 0, &[]))),
            (ok, Asked::to(&p, 1, "from the other shard", exec(0, OP_GET_BALANCE, a, 0, &[]))),
        ];
        sleep(Duration::from_millis(500));
        for (_, a) in &all {
            assert!(a.waits(), "{} was answered", a.what);
        }
        let balance = |shard, id| {
            let mut to = TcpStream::connect(("127.0.0.1", p.port + shard)).unwrap();
            let r = call(&mut to, frame(1, ALLOW_UNDURABLE, OP_GET_BALANCE, 0, id, 0, &[]));
            i64::from_le_bytes(r.body[..8].try_into().unwrap())
        };
        assert_eq!((balance(0, a), balance(1, b)), (102, 100), "the transfer went on without the standby");
        assert!(
            p.status("live=2") && p.status(&format!("writes_waiting={}", all.len() + 1)),
            "{}",
            ask(admin, "STATUS")
        );

        assert_eq!(ask(admin, "DEBUG REPL-PAUSE 0").trim(), "OK");
        for (want, a) in &mut all {
            let r = a.answer();
            assert_eq!(r.status, *want as u16, "{} {r:?}", a.what);
            assert!(r.flags & DURABLE != 0 || a.what.starts_with("lookup"), "{} {r:?}", a.what);
        }
        settled(&p, &s);
        assert_eq!((balance(0, a), balance(1, b)), (102, 101));
    }
}

/// Every OK stands for two copies: the write is in the standby's log when the OK arrives.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn at_each_ok_the_write_is_in_the_standbys_log() {
    for standby in [cxx_bin(), rust_bin()] {
        let pair = Pair::new("pr-ok", rust_bin());
        let p = pair.primary(&NEVER_ALONE);
        let s = pair.standby(&standby, &[], &[]).up();
        let mut c = Client::new(&p);
        let create = frame(2, 0, TYPE_ID, 0, ObjectId::NULL, 0, &create_args(100, 1, b"a@b", b"n"));
        let id = c.one(0, create);
        let uuid = snc_core::recover(&p.dir).unwrap().2.uuid;
        let deposit = frame(1, 0, OP_DEPOSIT, 0, id, 0, &amount_args(1, 1));
        for _ in 0..500 {
            let r = call(&mut c.conns[0], deposit.clone());
            assert_eq!(r.status, Status::Ok as u16);
            let last = *snc_core::wal::segments(&s.dir, 0).unwrap().last().unwrap();
            let mut there = 0;
            let _ = snc_core::wal::scan(&s.dir, 0, &uuid, last, |rec| {
                if (rec.id, rec.rec_type) == (id, RecType::Update) {
                    there = there.max(rec.version);
                }
            });
            assert!(there >= r.version, "version {} acknowledged, {there} on the standby", r.version);
        }
    }
}

fn wait_for(n: &Node, what: &str) {
    let start = Instant::now();
    while !n.status(what) {
        assert!(start.elapsed() < Duration::from_secs(20), "{what}: {} {}", ask(n.port + SHARDS, "STATUS"), n.log());
        sleep(Duration::from_millis(20));
    }
}

/// Its standby comes late, goes away, comes back, and hangs. One primary may go on alone after 300 ms, one never.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn a_standby_that_is_late_or_away_or_hangs() {
    for standby in [cxx_bin(), rust_bin()] {
        let pair = Pair::new("pr-away", rust_bin());
        let p = pair.primary(&ALONE);
        wait_for(&p, "degraded=2");
        assert!(p.status("role=p") && p.status("achievable=local") && p.status("min_copies=1") && p.status("live=0"));
        let mut c = Client::new(&p);
        c.burst(500);
        let mut s = pair.standby(&standby, &[], &[]).up();
        for hangs in [false, true, false] {
            wait_for(&p, "achievable=ha");
            assert!(p.status("degraded=0") && p.status("live=2"));
            c.burst(500);
            if hangs {
                signal(&s, "-STOP");
            } else {
                s.kill();
            }
            c.burst(500); // these wait for 300 ms, and then for nobody
            assert!(p.status("degraded=2") && p.status("achievable=local"));
            if hangs {
                signal(&s, "-CONT");
            } else {
                s = pair.standby(&standby, &[], &[]).up();
            }
        }
        wait_for(&p, "achievable=ha");
        settled(&p, &s);
        let (log, say) = (p.log(), |what: &str| format!("snc: shard 1: {what}\n"));
        // A standby that the machine holds up for 300 ms is down for that time too.
        let (down, up) = (
            say("standby unreachable, continuing without it"),
            say("standby caught up, replication is synchronous again"),
        );
        assert!(log.matches(&down).count() >= 4, "{log}");
        assert_eq!(log.matches(&down).count(), log.matches(&up).count(), "{log}");
        assert!(log.contains("standby shard 1 stopped acking: treating it as down\n"), "{log}");
        drop((p, s));

        // The same directories, and a primary that waits for ever, as C++ does.
        let p = pair.primary(&NEVER_ALONE);
        assert!(p.status("min_copies=2") && p.status("reduced=1") && p.status("achievable=wait"));
        let mut c = TcpStream::connect(("127.0.0.1", p.port)).unwrap();
        c.write_all(&frame(7, 0, 0, 0, ObjectId::NULL, 0, &[])).unwrap();
        c.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        assert!(c.peek(&mut [0]).is_err(), "an OK with one copy");
        let s = pair.standby(&standby, &[], &[]).up();
        c.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
        assert_eq!(read_resp(&mut c).status, Status::Ok as u16);
        wait_for(&p, "achievable=ha");
        assert!(p.status("reduced=0"));
        settled(&p, &s);
    }
}

/// What a start recovered is served at once, but the answer to a numbered request that ran before stands for two copies.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn a_resend_after_a_restart_waits_for_the_standby() {
    for standby in [cxx_bin(), rust_bin()] {
        let pair = Pair::new("pr-again", rust_bin());
        let mut p = pair.primary(&ALONE);
        let mut c = Client::new(&p);
        let create = frame(2, 0, TYPE_ID, 0, ObjectId::NULL, 0, &create_args(100, 1, b"a@b", b"n"));
        let id = c.one(0, create);
        let again = frame(1, SEQUENCED, OP_DEPOSIT, 0, id, 0, &numbered(c.sessions[0].0, 1, &amount_args(1, 1)));
        let first = call(&mut c.conns[0], again.clone());
        assert_eq!(first.status, Status::Ok as u16);
        drop(p);
        p = pair.primary(&NEVER_ALONE);
        let mut read = Asked::to(&p, 0, "read", frame(1, 0, OP_GET_BALANCE, 0, id, 0, &[]));
        assert_eq!(read.answer().flags, DURABLE);
        let mut resent = Asked::to(&p, 0, "resend", again);
        sleep(Duration::from_millis(500));
        assert!(resent.waits());
        let _s = pair.standby(&standby, &[], &[]).up();
        let r = resent.answer();
        assert_eq!((r.status, r.id, r.version, r.flags & 5), (Status::Ok as u16, id, first.version, 5));
    }
}

/// Without --replica-of's promise: an OK is for this node's copy, and the standby follows.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn an_async_primary_does_not_wait() {
    let pair = Pair::new("pr-async", rust_bin());
    let p = pair.primary(&["--async-replica", "--accept-acked-write-loss", "--debug-admin"]);
    let mut c = Client::new(&p);
    c.burst(300);
    let s = pair.standby(&cxx_bin(), &[], &[]).up();
    settled(&p, &s);
    let admin = p.port + SHARDS;
    assert!(p.status("role=p") && p.status("achievable=local") && p.status("degraded=0"));
    ask(admin, "DEBUG REPL-PAUSE 1");
    c.burst(300);
    let unacked = |n: &str| ask(admin, "RESOURCES").split(n).nth(1).unwrap().split(' ').next().unwrap().parse::<u64>();
    assert!(unacked("wal_unacked=").unwrap() > 100 && unacked("repl_retained=").unwrap() > 10_000);
    ask(admin, "DEBUG REPL-PAUSE 0");
    settled(&p, &s);
    assert_eq!((unacked("wal_unacked="), unacked("repl_retained=")), (Ok(0), Ok(0)));
}

/// Checkpoints go on while the standby is away, and keep the log it lacks.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn checkpoints_keep_the_log_that_the_standby_lacks() {
    let pair = Pair::new("pr-ckpt", rust_bin());
    let p = pair.primary(&[&ALONE[..], &["--checkpoint-s", "0.2"]].concat());
    let s = pair.standby(&rust_bin(), &[], &[]).up();
    let mut c = Client::new(&p);
    c.burst(100);
    settled(&p, &s);
    drop(s);
    let segments = || fs::read_dir(p.dir.join("wal/s000")).unwrap().count();
    let done = || {
        let h = ask(p.port + SHARDS, "HEALTH");
        h.split("ckpt_done=").nth(1).unwrap().split(' ').next().unwrap().parse::<u64>().unwrap()
    };
    let start = Instant::now();
    while segments() < 5 {
        c.burst(2000);
        assert!(start.elapsed() < Duration::from_secs(60));
    }
    let (was, had) = (done(), segments());
    while done() < was + 3 {
        sleep(Duration::from_millis(20));
    }
    assert!(segments() >= had, "the log went although the standby lacks it");
    let s = pair.standby(&rust_bin(), &[], &[]).up();
    settled_ends(&p, &s);
    let was = done();
    while done() < was + 3 {
        sleep(Duration::from_millis(20));
    }
    assert!(segments() <= 3, "{} segments stay for nobody", segments());
    let (dp, ds) = (p.dir.clone(), s.dir.clone());
    drop((p, s));
    // What an account no longer has to remember goes without a record, so a checkpoint of the primary may lack it.
    let known = |d| objects(d).into_iter().map(|(id, v, p)| (id, v, p[..8].to_vec())).collect::<Vec<_>>();
    assert!(known(&dp) == known(&ds));
}
