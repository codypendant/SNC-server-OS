//! What may wait for the disk, and what is refused then (docs/S1_ADMISSION.md). Nothing is flushed until `commit`.

use snc_core::account::*;
use snc_core::testdir::{TestDir, leases};
use snc_core::{Admission, Config, Durability, ExecOptions, ObjectId, Pending, Seq, Shard, Status, init};

const DEPOSIT_RECORD: u64 = 256;
const DEPOSIT_WAITER: u64 = 256 + 16;
/// Worst case: the account at its largest, and another one of the shard.
const DEPOSIT_WAL: u64 = 2 * 33024;

fn shard(d: &TestDir, admission: Admission) -> Shard {
    init(d.path(), &leases()).unwrap();
    Shard::open_with(d.path(), &leases(), &Config { admission, ..Config::default() }).unwrap()
}

fn account(s: &mut Shard) -> ObjectId {
    let p = s.create(TYPE_ID, &create_args(0, 1, b"a@b", b"n"));
    s.wait(p).id
}

fn deposit(s: &mut Shard, id: ObjectId) -> Pending {
    s.execute(id, OP_DEPOSIT, &amount_args(1, 1), ExecOptions::default())
}

fn waits(s: &mut Shard, p: Pending) -> Pending {
    s.ready(p).expect_err("should wait")
}

fn refused(s: &mut Shard, p: Pending, id: ObjectId) {
    let r = s.ready(p).expect("a refusal is answered at once");
    assert_eq!((r.status, r.version, r.durable, r.id, &r.result[..]), (Status::Overloaded, 0, false, id, &[][..]));
}

fn applied() -> ExecOptions {
    ExecOptions { durability: Durability::Applied, ..Default::default() }
}

#[test]
fn answers_wait_within_their_budget() {
    let d = TestDir::new("waiters");
    let mut s = shard(&d, Admission { waiter_bytes: 4 * DEPOSIT_WAITER + 256, ..Default::default() });
    let (a, b, c) = (account(&mut s), account(&mut s), account(&mut s));
    let held: Vec<Pending> = (0..4)
        .map(|_| {
            let p = deposit(&mut s, a);
            waits(&mut s, p)
        })
        .collect();
    assert_eq!((s.stats().waiters, s.stats().waiter_bytes), (4, 4 * DEPOSIT_WAITER));

    let missing = ObjectId::new(1, 1);
    for id in [a, missing] {
        let p = deposit(&mut s, id);
        refused(&mut s, p, id); // whether it exists or not
    }
    let read = s.execute(a, OP_GET_BALANCE, &[], ExecOptions::default());
    refused(&mut s, read, a);
    let delete = s.delete(b, ExecOptions::default()); // two waiters
    refused(&mut s, delete, b);
    let find = s.lookup(EMAIL_INDEX, b"a@b", 9, false);
    refused(&mut s, find, ObjectId::NULL);
    let nobody = s.lookup(EMAIL_INDEX, b"nobody", 9, false);
    assert_eq!(s.ready(nobody).unwrap().status, Status::Ok);
    assert_eq!((s.stats().refused_waiter, s.stats().refused_wal_buffer), (5, 0));

    let peek = s.execute(a, OP_GET_BALANCE, &[], ExecOptions { allow_undurable: true, ..Default::default() });
    assert_eq!(s.ready(peek).unwrap().version, 5);
    let durable = s.execute(b, OP_GET_BALANCE, &[], ExecOptions::default());
    assert_eq!(s.ready(durable).unwrap().version, 1);
    let p = s.execute(b, OP_DEPOSIT, &amount_args(1, 1), applied());
    assert_eq!(s.ready(p).unwrap().version, 2);
    let gone = s.delete(c, applied()); // its tombstone takes the last room
    assert_eq!(s.ready(gone).unwrap().status, Status::Ok);
    let full = s.create(TYPE_ID, &create_args(1, 1, b"", b""));
    refused(&mut s, full, ObjectId::NULL);

    s.commit();
    for (p, version) in held.into_iter().zip(2..) {
        assert_eq!(s.ready(p).unwrap().version, version);
    }
    assert_eq!((s.stats().waiters, s.stats().waiter_bytes), (0, 0));
    let p = deposit(&mut s, a);
    assert_eq!(s.wait(p).version, 6);
}

#[test]
fn records_wait_within_their_budget() {
    let d = TestDir::new("walbudget");
    let mut s = shard(&d, Admission { wal_buffer_bytes: DEPOSIT_WAL + 3 * DEPOSIT_RECORD, ..Default::default() });
    let (a, b) = (account(&mut s), account(&mut s));
    for _ in 0..4 {
        let p = deposit(&mut s, a);
        let _ = waits(&mut s, p);
    }
    for _ in 0..2 {
        let p = s.execute(a, OP_DEPOSIT, &amount_args(1, 1), applied());
        refused(&mut s, p, a);
    }
    assert_eq!((s.stats().refused_wal_buffer, s.stats().refused_waiter), (2, 0));
    // These need less.
    let p = s.create(TYPE_ID, &create_args(1, 1, b"", b""));
    let _ = waits(&mut s, p);
    let p = s.delete(b, ExecOptions::default());
    let _ = waits(&mut s, p);
    s.commit();
    let p = deposit(&mut s, a);
    assert_eq!(s.wait(p).version, 6);
}

/// The budget counts every buffer that waits, not only the last, and is free again once they are on disk.
#[test]
fn records_of_many_flushes_wait_within_one_budget() {
    let d = TestDir::new("manyflushes");
    let budget = 5 << 20;
    let mut s = shard(&d, Admission { wal_buffer_bytes: budget, ..Default::default() });
    let a = account(&mut s);
    for _ in 0..2 {
        let mut n = 0;
        loop {
            let p = s.execute(a, OP_DEPOSIT, &amount_args(1, 1), applied());
            if s.ready(p).unwrap().status != Status::Ok {
                break;
            }
            n += 1;
            assert!(n * DEPOSIT_RECORD < 2 * budget, "no limit");
        }
        assert_eq!(n, (budget - DEPOSIT_WAL) / DEPOSIT_RECORD + 1);
        s.commit();
    }
}

#[test]
fn a_request_over_the_whole_budget_still_runs_alone() {
    let d = TestDir::new("alone");
    let mut s = shard(&d, Admission { wal_buffer_bytes: 1, waiter_bytes: 1 });
    let a = account(&mut s);
    for version in 2..5 {
        let p = deposit(&mut s, a);
        let p = waits(&mut s, p);
        let next = deposit(&mut s, a);
        refused(&mut s, next, a);
        let next = s.create(TYPE_ID, &create_args(0, 1, b"", b""));
        refused(&mut s, next, ObjectId::NULL);
        let next = s.delete(a, applied());
        refused(&mut s, next, a);
        assert_eq!(s.wait(p).version, version);
    }
    assert_eq!((s.stats().refused_wal_buffer, s.stats().refused_waiter), (9, 0));
    let empty = account(&mut s);
    let p = s.delete(empty, ExecOptions::default());
    assert_eq!(s.wait(p).status, Status::Ok);
}

/// A request in a session logs the session too. One refused for room was not run, so its number is still free.
#[test]
fn a_session_needs_room_in_the_log() {
    let d = TestDir::new("session-room");
    let mut s = shard(&d, Admission { wal_buffer_bytes: DEPOSIT_RECORD + DEPOSIT_WAL, ..Default::default() });
    let id = account(&mut s);
    let p = s.open_session();
    let session = s.wait(p).id;
    let numbered = |s: &mut Shard, n| {
        let opts = ExecOptions { session: Some(Seq { session, n }), ..Default::default() };
        s.execute(id, OP_DEPOSIT, &amount_args(1, 1), opts)
    };
    let first = deposit(&mut s, id);
    let first = waits(&mut s, first);
    let p = numbered(&mut s, 1);
    refused(&mut s, p, id);
    let second = deposit(&mut s, id);
    let second = waits(&mut s, second);
    assert_eq!((s.stats().refused_wal_buffer, s.stats().refused_replay), (1, 0));
    s.commit();
    assert_eq!([first, second].map(|p| s.ready(p).unwrap().version), [2, 3]);
    let p = numbered(&mut s, 1);
    assert_eq!((s.wait(p).version, s.stats().refused_wal_buffer), (4, 1));
}
