//! U-7 at the library boundary (experiments/u7_refusal_durability/README.md). `snc_rs_server` hides it
//! because it commits a whole batch before answering; this is what a pipelined caller of `Shard` could do
//! before the U-7 fix. It now reports no violation: every post-lookup reply stays pending until the crash.
//! Usage: cargo run --release --example u7_refusal

use snc_core::account::{self, APP_INSUFFICIENT_FUNDS, OP_DEPOSIT, OP_GET_BALANCE, OP_WITHDRAW, TYPE_ID};
use snc_core::testdir::{TestDir, leases};
use snc_core::{ExecOptions, ObjectId, Shard, Status, init};

fn main() {
    let dir = TestDir::new("u7");
    init(dir.path(), &leases()).unwrap();
    let mut s = Shard::open(dir.path(), &leases()).unwrap();
    let c = s.create(TYPE_ID, &account::create_args(100, 1, b"e", b"n"));
    let id = s.wait(c).id;
    println!("created, balance 100, durable_lsn {}", s.durable_lsn());

    let w = s.execute(id, OP_WITHDRAW, &account::amount_args(100, 2), ExecOptions::default());
    let w = s.ready(w).expect_err("withdraw 100 waits for durability");
    let p1 = s.execute(id, OP_WITHDRAW, &account::amount_args(50, 3), ExecOptions::default());
    let p2 = s.execute(
        id,
        OP_DEPOSIT,
        &account::amount_args(1, 4),
        ExecOptions { expected_version: 1, ..Default::default() },
    );
    let p3 = s.execute(id, OP_GET_BALANCE, &[], ExecOptions::default());
    let r1 = s.ready(p1);
    let r2 = s.ready(p2);
    let r3 = s.ready(p3);
    println!("W  withdraw 100: pending (durable_lsn {})", s.durable_lsn());
    println!("P1 withdraw 50: {r1:?}");
    println!("P2 deposit 1, expected_version 1: {r2:?}");
    println!("P3 get_balance: {}", if r3.is_err() { "pending (waits)" } else { "released" });
    let h = s.create(TYPE_ID, &account::create_args(0, 5, b"h", b"h"));
    let hid = ObjectId { hi: id.hi, lo: id.lo + 1 };
    let e1 = s.execute(hid, OP_DEPOSIT, b"xyz", ExecOptions::default());
    let e2 = s.execute(hid, 9999, &[], ExecOptions::default());
    let (e1, e2) = (s.ready(e1), s.ready(e2));
    println!("H  create: pending; E1 deposit with 3-byte args on H: {e1:?}");
    println!("E2 op 9999 on H: {e2:?}");
    drop((w, r3, h));
    drop(s); // crash: the buffered withdraw was never written

    let s = Shard::open(dir.path(), &leases()).unwrap();
    let o = s.objects().find(|(k, _)| **k == id).unwrap().1;
    let balance = account::balance(&o.payload).0;
    println!("recovered: balance {balance}, version {}", o.version);
    let p1_bad =
        matches!(&r1, Ok(r) if r.status == Status::App && r.app_code == APP_INSUFFICIENT_FUNDS) && balance >= 50;
    let p2_bad = matches!(&r2, Ok(r) if r.status == Status::VersionConflict) && o.version == 1;
    let h_lost = s.objects().all(|(k, _)| *k != hid);
    let e_bad = h_lost && [&e1, &e2].iter().any(|r| matches!(r, Ok(r) if r.status != Status::NotFound));
    println!("recovered: H {}", if h_lost { "absent (E_NOT_FOUND)" } else { "present" });
    println!(
        "VERDICT: {}",
        if p1_bad || p2_bad || e_bad {
            "U-7 VIOLATION (a released reply names state the crash lost)"
        } else {
            "no violation"
        }
    );
}
