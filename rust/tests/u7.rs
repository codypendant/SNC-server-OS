//! U-7 (docs/U7_REFUSAL_DURABILITY.md, accepted as design direction in
//! docs/handoff/U7_Owner_Decision.md): a reply produced after the lookup waits for the writes it
//! observed, whatever its status (R-U7-1), unless the request opted out (R-U7-5). A crash is a
//! `Shard` dropped without a commit: its buffered records are never written.

use snc_core::account::*;
use snc_core::testdir::{TestDir, leases};
use snc_core::{Durability, ExecOptions, ObjectId, Pending, Reply, Shard, Status, init};

const DEFAULT: ExecOptions =
    ExecOptions { expected_version: 0, durability: Durability::Durable, allow_undurable: false, session: None };
const UNDURABLE: ExecOptions = ExecOptions { allow_undurable: true, ..DEFAULT };
const APPLIED: ExecOptions = ExecOptions { durability: Durability::Applied, ..DEFAULT };

fn fresh(tag: &str) -> (TestDir, Shard) {
    let d = TestDir::new(tag);
    init(d.path(), &leases()).unwrap();
    let s = Shard::open(d.path(), &leases()).unwrap();
    (d, s)
}

fn account(s: &mut Shard, balance: i64) -> ObjectId {
    let p = s.create(TYPE_ID, &create_args(balance, 1, b"a@b.c", b"n"));
    let r = s.wait(p);
    assert_eq!(r.status, Status::Ok);
    r.id
}

fn held(p: Pending, s: &mut Shard, what: &str) -> Pending {
    match s.ready(p) {
        Ok(r) => panic!("{what}: released before the state it observed is durable: {r:?}"),
        Err(p) => p,
    }
}

fn at_once(p: Pending, s: &mut Shard, what: &str) -> Reply {
    s.ready(p).unwrap_or_else(|_| panic!("{what}: should be answered at once"))
}

fn outcome(r: &Reply) -> (Status, u16, u64) {
    (r.status, r.app_code, r.version)
}

/// A crash loses the withdraw the refusals were computed from; none of them was released.
#[test]
fn refusals_from_undurable_state_wait_and_a_crash_leaves_nothing_released() {
    let (d, mut s) = fresh("u7-refusal");
    let id = account(&mut s, 100);
    let empty = account(&mut s, 0);
    let w = held(s.execute(id, OP_WITHDRAW, &amount_args(100, 2), DEFAULT), &mut s, "withdraw 100");
    let p1 = held(s.execute(id, OP_WITHDRAW, &amount_args(50, 3), DEFAULT), &mut s, "P1 insufficient funds");
    let v1 = ExecOptions { expected_version: 1, ..DEFAULT };
    let p2 = held(s.execute(id, OP_DEPOSIT, &amount_args(1, 4), v1), &mut s, "P2 version conflict");
    let p3 = held(s.execute(id, OP_GET_BALANCE, &[], DEFAULT), &mut s, "P3 read");
    let p5 = held(s.delete(id, v1), &mut s, "P5 delete version conflict");
    let p4 = at_once(s.execute(id, OP_GET_BALANCE, &[], UNDURABLE), &mut s, "P4 allow_undurable read");
    assert_eq!((balance(&p4.result).0, p4.durable), (0, false));
    let dep = held(s.execute(empty, OP_DEPOSIT, &amount_args(5, 5), DEFAULT), &mut s, "deposit 5");
    let p6 = held(s.delete(empty, DEFAULT), &mut s, "P6 delete refused NOT_EMPTY");
    drop((w, p1, p2, p3, p5, dep, p6));
    drop(s);

    let s = Shard::open(d.path(), &leases()).unwrap();
    let (_, o) = s.objects().find(|(k, _)| **k == id).unwrap();
    assert_eq!((balance(&o.payload).0, o.version), (100, 1), "the crash lost the withdraw");
    let (_, o) = s.objects().find(|(k, _)| **k == empty).unwrap();
    assert_eq!((balance(&o.payload).0, o.version), (0, 1), "the crash lost the deposit");
}

#[test]
fn refusals_from_undurable_state_are_released_by_the_commit() {
    let (_d, mut s) = fresh("u7-commit");
    let id = account(&mut s, 100);
    let w = held(s.execute(id, OP_WITHDRAW, &amount_args(100, 2), DEFAULT), &mut s, "withdraw 100");
    let v1 = ExecOptions { expected_version: 1, ..DEFAULT };
    let cases = [
        (s.execute(id, OP_WITHDRAW, &amount_args(50, 3), DEFAULT), (Status::App, APP_INSUFFICIENT_FUNDS, 2)),
        (s.execute(id, OP_DEPOSIT, &amount_args(1, 4), v1), (Status::VersionConflict, 0, 2)),
        (s.execute(id, OP_DEPOSIT, &amount_args(0, 4), DEFAULT), (Status::BadArgs, 0, 2)),
        (s.execute(id, OP_DEPOSIT, &[0; 3], DEFAULT), (Status::BadArgs, 0, 2)),
        (s.execute(id, OP_GET, &[1], DEFAULT), (Status::BadArgs, 0, 0)),
        (s.execute(id, 9999, &[], DEFAULT), (Status::UnknownOp, 0, 0)),
        (s.execute(id, OP_CREATE, &[], DEFAULT), (Status::UnknownOp, 0, 0)),
        (s.delete(id, v1), (Status::VersionConflict, 0, 2)),
    ];
    let cases: Vec<_> =
        cases.into_iter().enumerate().map(|(i, (p, want))| (held(p, &mut s, &format!("case {i}")), want)).collect();
    s.commit();
    assert!(s.ready(w).is_ok());
    for (i, (p, want)) in cases.into_iter().enumerate() {
        let r = s.ready(p).unwrap();
        assert_eq!((outcome(&r), r.durable), (want, true), "case {i}");
    }
}

/// E1-E3 reveal that H was created; a crash loses H, and none of them was released.
#[test]
fn errors_after_the_lookup_do_not_reveal_an_undurable_create() {
    let (d, mut s) = fresh("u7-exist");
    let id = account(&mut s, 0);
    let h = held(s.create(TYPE_ID, &create_args(0, 5, b"h", b"h")), &mut s, "create H");
    let hid = ObjectId { hi: id.hi, lo: id.lo + 1 };
    assert!(s.objects().any(|(k, _)| *k == hid), "IDs are minted in sequence");
    let e1 = held(s.execute(hid, OP_DEPOSIT, b"xyz", DEFAULT), &mut s, "E1 bad args");
    let e2 = held(s.execute(hid, 9999, &[], DEFAULT), &mut s, "E2 unknown op");
    let e3 = held(s.execute(hid, OP_CREATE, &[], DEFAULT), &mut s, "E3 create op as exec");
    let unminted = ObjectId { hi: id.hi, lo: id.lo + 2 };
    let e4 = at_once(s.execute(unminted, OP_DEPOSIT, b"xyz", DEFAULT), &mut s, "E4 unminted ID");
    assert_eq!((outcome(&e4), e4.durable), ((Status::NotFound, 0, 0), false));
    drop((h, e1, e2, e3));
    drop(s);

    let s = Shard::open(d.path(), &leases()).unwrap();
    assert!(s.objects().all(|(k, _)| *k != hid), "the crash lost H");
}

/// R-U7-5: `allow_undurable`, and APPLIED on a mutation or delete, answer at once; `durable` says
/// whether what they observed was durable. APPLIED means nothing to a read.
#[test]
fn opted_out_requests_answer_at_once() {
    let (_d, mut s) = fresh("u7-modes");
    let id = account(&mut s, 100);
    let w = s.execute(id, OP_WITHDRAW, &amount_args(100, 2), DEFAULT);
    let v1 = |o: ExecOptions| ExecOptions { expected_version: 1, ..o };
    for (what, opts) in [("allow_undurable", UNDURABLE), ("APPLIED", APPLIED)] {
        let r = at_once(s.execute(id, OP_WITHDRAW, &amount_args(50, 3), opts), &mut s, what);
        assert_eq!((outcome(&r), r.durable), ((Status::App, APP_INSUFFICIENT_FUNDS, 2), false), "{what}");
        let r = at_once(s.execute(id, OP_DEPOSIT, &amount_args(1, 4), v1(opts)), &mut s, what);
        assert_eq!((outcome(&r), r.durable), ((Status::VersionConflict, 0, 2), false), "{what}");
        let r = at_once(s.delete(id, v1(opts)), &mut s, what);
        assert_eq!((outcome(&r), r.durable), ((Status::VersionConflict, 0, 2), false), "{what}");
    }
    let _ = held(s.execute(id, OP_GET, &[1], APPLIED), &mut s, "a read's error with APPLIED");
    s.commit();
    assert!(s.ready(w).is_ok());
    let r = at_once(s.execute(id, OP_WITHDRAW, &amount_args(50, 3), UNDURABLE), &mut s, "quiet, allow_undurable");
    assert_eq!((r.status, r.durable), (Status::App, true));
}

#[test]
fn quiet_objects_and_pre_state_replies_answer_at_once() {
    let (_d, mut s) = fresh("u7-quiet");
    let id = account(&mut s, 10);
    let r = at_once(s.execute(id, OP_WITHDRAW, &amount_args(11, 2), DEFAULT), &mut s, "quiet refusal");
    assert_eq!((outcome(&r), r.durable), ((Status::App, APP_INSUFFICIENT_FUNDS, 1), true));
    let r = at_once(s.execute(id, OP_DEPOSIT, &[0; 3], DEFAULT), &mut s, "quiet request error");
    assert_eq!((r.status, r.durable), (Status::BadArgs, true));
    let _pending = s.execute(id, OP_DEPOSIT, &amount_args(1, 3), DEFAULT);
    for (what, p) in [
        ("unknown type", s.create(77, &[])),
        ("create args length", s.create(TYPE_ID, &[0; 185])),
        ("create validate", s.create(TYPE_ID, &create_args(-1, 1, b"", b""))),
    ] {
        let r = at_once(p, &mut s, what);
        assert!(r.status != Status::Ok && !r.durable, "{what}: {r:?}");
    }
}

#[test]
fn not_found_on_an_undurable_tombstone_waits_unless_opted_out() {
    let (_d, mut s) = fresh("u7-tomb");
    let id = account(&mut s, 0);
    let del = s.delete(id, APPLIED);
    assert_eq!(at_once(del, &mut s, "APPLIED delete").status, Status::Ok);
    let _ = held(s.execute(id, OP_GET, &[], DEFAULT), &mut s, "read of an undurable tombstone");
    let _ = held(s.execute(id, OP_DEPOSIT, &amount_args(1, 2), DEFAULT), &mut s, "mutation of an undurable tombstone");
    let _ = held(s.delete(id, DEFAULT), &mut s, "delete of an undurable tombstone");
    for (what, p) in [
        ("allow_undurable read", s.execute(id, OP_GET, &[], UNDURABLE)),
        ("APPLIED mutation", s.execute(id, OP_DEPOSIT, &amount_args(1, 2), APPLIED)),
        ("APPLIED delete", s.delete(id, APPLIED)),
    ] {
        let r = at_once(p, &mut s, what);
        assert_eq!((r.status, r.durable), (Status::NotFound, false), "{what}");
    }
}
