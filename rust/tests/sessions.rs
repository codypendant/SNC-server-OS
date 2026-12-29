//! docs/RETRIES.md on one shard: a request sent again runs once, whatever was lost in between.

use std::os::unix::fs::FileExt;
use std::process::Command;

use snc_core::account::*;
use snc_core::testdir::{TestDir, leases};
use snc_core::wal::{self, BLOCK};
use snc_core::{Admission, Config, ExecOptions, ObjectId, Pending, Reply, Seq, Shard, Status, init, now_s};

fn deposit(s: &mut Shard, session: ObjectId, n: u64, id: ObjectId, cents: i64) -> Pending {
    let opts = ExecOptions { session: Some(Seq { session, n }), ..Default::default() };
    s.execute(id, OP_DEPOSIT, &amount_args(cents, 1), opts)
}

fn balance(s: &mut Shard, id: ObjectId) -> i64 {
    let p = s.execute(id, OP_GET_BALANCE, &[], ExecOptions::default());
    i64::from_le_bytes(s.wait(p).result[..8].try_into().unwrap())
}

/// A session and an account with nothing on it.
fn two(s: &mut Shard) -> (ObjectId, ObjectId) {
    let p = s.open_session();
    let session = s.wait(p).id;
    let p = s.create(TYPE_ID, &create_args(0, 1, b"a@b", b"n"));
    (session, s.wait(p).id)
}

#[test]
fn an_answer_from_a_session_waits_for_its_record_or_is_refused_as_one() {
    let d = TestDir::new("session-waits");
    init(d.path(), &leases()).unwrap();
    let admission = Admission { waiter_bytes: 1000, ..Default::default() };
    let mut s = Shard::open_with(d.path(), &leases(), &Config { admission, ..Config::default() }).unwrap();
    let (session, id) = two(&mut s);
    let first = deposit(&mut s, session, 1, id, 5);
    let first = s.ready(first).unwrap_err();
    let again = deposit(&mut s, session, 1, id, 5);
    let again = s.ready(again).unwrap_err();
    let held: Vec<Pending> = std::iter::from_fn(|| {
        let p = s.execute(id, OP_GET_BALANCE, &[], ExecOptions::default());
        s.ready(p).err()
    })
    .collect();
    assert!(!held.is_empty());
    let known = |r: &Reply| (r.status, r.replayed, r.version, r.durable, r.id);
    for (n, cents, replayed, counted) in [(1, 5, true, 1), (1, 6, false, 1), (1, 5, true, 2)] {
        let p = deposit(&mut s, session, n, id, cents);
        assert_eq!(known(&s.ready(p).unwrap()), (Status::Overloaded, replayed, 0, false, id));
        assert_eq!(s.stats().refused_replay, counted);
    }
    s.commit();
    for (p, replayed) in [(first, false), (again, true)] {
        assert_eq!(known(&s.ready(p).unwrap()), (Status::Ok, replayed, 2, true, id));
    }
    for (n, cents, status, replayed) in [
        (1, 6, Status::BadArgs, false),
        (0, 5, Status::BadArgs, false),
        (2, 5, Status::Ok, false),
        (1, 5, Status::ReplayedOld, true),
    ] {
        let p = deposit(&mut s, session, n, id, cents);
        let r = s.wait(p);
        assert_eq!((r.status, r.replayed), (status, replayed), "number {n}, {cents} cents");
    }
    for p in held {
        s.wait(p);
    }
    assert_eq!(balance(&mut s, id), 10);
}

/// The last write is cut off at every 56th byte, as a lost tail leaves it. The object and what the session says of it are
/// one group: whether both are there or neither, the request sent again leaves it done once.
#[test]
fn a_request_cut_off_anywhere_is_done_once_when_sent_again() {
    let d = TestDir::new("session-cut");
    init(d.path(), &leases()).unwrap();
    let mut s = Shard::open(d.path(), &leases()).unwrap();
    let (session, id) = two(&mut s);
    let p = s.open_session();
    let maker = s.wait(p).id;
    let seg = wal::stream_dir(d.path(), 0).join(format!("{:016x}.wal", wal::segments(d.path(), 0).unwrap()[0]));
    let end = |file: &[u8]| file.iter().rposition(|&b| b != 0).unwrap() / BLOCK * BLOCK + BLOCK;
    let before = end(&std::fs::read(&seg).unwrap());
    let p = deposit(&mut s, session, 1, id, 5);
    let q = s.create_in(Seq { session: maker, n: 1 }, id, TYPE_ID, 0, &create_args(7, 1, b"", b""));
    s.wait(p);
    let made = s.wait(q).id;
    assert_eq!(made.slot(), id.slot());
    drop(s);
    let whole = std::fs::read(&seg).unwrap();
    let mut replays = [0; 2];
    for cut in (before..=end(&whole)).step_by(56) {
        let c = TestDir::new("session-cut-copy");
        assert!(Command::new("cp").arg("-a").arg(d.path()).arg(c.path()).status().unwrap().success());
        let to = wal::stream_dir(c.path(), 0).join(seg.file_name().unwrap());
        std::fs::write(&to, &whole).unwrap();
        let f = std::fs::File::options().write(true).open(&to).unwrap();
        f.write_all_at(&vec![0; end(&whole) - cut], cut as u64).unwrap();
        let mut s = Shard::open(c.path(), &leases()).unwrap();
        let p = deposit(&mut s, session, 1, id, 5);
        let q = s.create_in(Seq { session: maker, n: 1 }, id, TYPE_ID, 0, &create_args(7, 1, b"", b""));
        let (a, b) = (s.wait(p), s.wait(q));
        assert_eq!((a.status, a.version, b.status, b.version), (Status::Ok, 2, Status::Ok, 1), "cut at {cut}");
        assert!(a.replayed >= b.replayed, "the later one is there without the earlier");
        assert!(!b.replayed || b.id == made);
        assert_eq!((balance(&mut s, id), balance(&mut s, b.id)), (5, 7), "cut at {cut}");
        assert_eq!(s.objects().filter(|(_, o)| o.type_id == TYPE_ID).count(), 2, "cut at {cut}");
        replays[0] += u32::from(a.replayed);
        replays[1] += u32::from(b.replayed);
    }
    assert!(replays[1] > 0 && replays[0] > replays[1], "{replays:?}");
}

/// Only what is older than the time to live goes, once, and with it nothing but sessions.
#[test]
fn expiry_takes_what_is_too_old_and_takes_it_once() {
    let d = TestDir::new("session-old");
    init(d.path(), &leases()).unwrap();
    let mut s = Shard::open(d.path(), &leases()).unwrap();
    let from = now_s();
    let (session, id) = two(&mut s);
    let p = deposit(&mut s, session, 1, id, 5);
    assert_eq!(s.wait(p).status, Status::Ok);
    let logged = |s: &Shard| s.wal().unwrap().next_lsn();
    let before = logged(&s);
    s.expire_sessions(from + 9, 10);
    s.expire_sessions(from.wrapping_sub(5), 0);
    s.expire_sessions(u32::MAX, u32::MAX);
    assert_eq!(logged(&s), before);
    s.expire_sessions(now_s() + 11, 10);
    s.expire_sessions(now_s() + 11, 10);
    assert_eq!(logged(&s), before + 1);
    for n in [1, 2] {
        let p = deposit(&mut s, session, n, id, 5);
        assert_eq!(s.wait(p).status, Status::SessionExpired);
    }
    assert_eq!(balance(&mut s, id), 5);
}
