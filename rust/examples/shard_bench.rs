//! In-process counterpart of `snc_bench --shards 1 --data-dir DIR --no-checkpoint`: load N accounts, then a closed
//! loop of `depth` outstanding ops (reads% GET_BALANCE, the rest DEPOSIT 1), every op durable. One batch = `depth`
//! ops, one commit, then the replies. Then a timed reopen (recovery of the whole WAL).
//! Usage: cargo run --release --example shard_bench -- DIR [OBJECTS] [SECONDS] [DEPTH] [READS%] [REOPEN 1|0]

use std::path::Path;
use std::time::Instant;

use snc_core::account::{self, OP_DEPOSIT, OP_GET_BALANCE, TYPE_ID};
use snc_core::testdir::leases;
use snc_core::{ExecOptions, ObjectId, Shard, Status, init};

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let dir = Path::new(&a[1]);
    let arg = |i: usize, d: u64| a.get(i).map_or(d, |s| s.parse().unwrap());
    let (objects, seconds, depth, reads, reopen) =
        (arg(2, 100_000), arg(3, 10), arg(4, 32) as usize, arg(5, 0), arg(6, 1));
    init(dir, &leases()).unwrap();
    let mut s = Shard::open(dir, &leases()).unwrap();

    let t = Instant::now();
    let mut ids: Vec<ObjectId> = Vec::with_capacity(objects as usize);
    let mut pend = Vec::with_capacity(4096);
    for i in 0..objects {
        let email = format!("user0.{i}@example.com");
        pend.push(s.create(TYPE_ID, &account::create_args(1_000_000, i, email.as_bytes(), b"Customer")));
        if pend.len() == 4096 || i + 1 == objects {
            s.commit();
            for p in pend.drain(..) {
                let r = s.wait(p);
                assert_eq!(r.status, Status::Ok);
                ids.push(r.id);
            }
        }
    }
    let load_s = t.elapsed().as_secs_f64();

    let mut rng = 0x5EEDu64;
    let mut next = || {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        rng
    };
    let deposit = account::amount_args(1, 0);
    let mut lat = Vec::new();
    let (mut ops, mut batches) = (0u64, 0u64);
    let start = Instant::now();
    while start.elapsed().as_secs() < seconds {
        let b = Instant::now();
        for _ in 0..depth {
            let id = ids[(next() % objects) as usize];
            pend.push(if next() % 100 < reads {
                s.execute(id, OP_GET_BALANCE, &[], ExecOptions::default())
            } else {
                s.execute(id, OP_DEPOSIT, &deposit, ExecOptions::default())
            });
        }
        s.commit();
        for p in pend.drain(..) {
            assert_eq!(s.wait(p).status, Status::Ok);
        }
        lat.push(b.elapsed().as_nanos() as u64);
        ops += depth as u64;
        batches += 1;
    }
    let run_s = start.elapsed().as_secs_f64();
    lat.sort_unstable();
    let q = |p: f64| lat[((lat.len() as f64 * p) as usize).min(lat.len() - 1)];
    let wal_mib = std::fs::read_dir(dir.join("wal/s000")).unwrap().count() as f64 * 64.0;
    let direct = s.direct_io();
    drop(s);
    let (mut recover_s, mut records) = (0.0, 0);
    if reopen == 1 {
        let t = Instant::now();
        let s = Shard::open(dir, &leases()).unwrap();
        recover_s = t.elapsed().as_secs_f64();
        records = s.durable_lsn();
        assert_eq!(s.objects().count() as u64, objects);
    }
    println!(
        "objects {objects} load {load_s:.2}s ({:.0} creates/s) depth {depth} reads {reads}% \
         ops/s {:.0} batches {batches} batch latency ns p50 {} p99 {} p99.9 {} \
         segments {} ({wal_mib:.0} MiB allocated) recovery {records} records in {recover_s:.2}s direct_io {direct}",
        objects as f64 / load_s,
        ops as f64 / run_s,
        q(0.5),
        q(0.99),
        q(0.999),
        wal_mib / 64.0,
    );
}
