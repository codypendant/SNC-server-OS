//! Duet probe for PR 843: clients change and delete the objects on both sides of every point where the walk stops at a
//! full window; a copy taken there and the final directory must both recover to exactly what the clients were told.
mod common;

use std::collections::HashMap;

use common::{Rng, state};
use snc_core::account::{OP_DEPOSIT, OP_WITHDRAW, TYPE_ID, amount_args, create_args};
use snc_core::testdir::{TestDir, leases, seg};
use snc_core::{Checkpointer, CkptConfig, Config, ExecOptions, ObjectId, Shard, Status, pacer};

fn start(d: &TestDir, shards: u16, ckpt: CkptConfig) -> (Checkpointer, Vec<Shard>) {
    let cfg = Config { ckpt, ..seg(64 << 20) };
    Shard::start(d.path(), &leases(), &cfg, shards, |_| {}, |_| Box::new(|| {})).unwrap()
}

fn all(shards: &[Shard]) -> Vec<HashMap<ObjectId, (u64, Vec<u8>)>> {
    shards.iter().map(state).collect()
}

fn create(s: &mut Shard, n: usize) -> Vec<ObjectId> {
    let made: Vec<_> = (0..n).map(|_| s.create(TYPE_ID, &create_args(0, 1, b"a@b", b"n"))).collect();
    s.commit();
    made.into_iter().map(|p| s.wait(p).id).collect()
}

/// Mutates objects at walk positions k-2..k+2 of `order`, waiting for each answer.
fn hit(s: &mut Shard, order: &[ObjectId], k: usize, rng: &mut Rng) -> usize {
    let mut n = 0;
    for i in k.saturating_sub(2)..(k + 3).min(order.len()) {
        let id = order[i];
        let p = match rng.below(4) {
            0 => s.delete(id, ExecOptions::default()),
            1 => s.execute(id, OP_WITHDRAW, &amount_args(1, 1), ExecOptions::default()),
            2 => s.create(TYPE_ID, &create_args(7, 1, b"x@y", b"m")),
            _ => s.execute(id, OP_DEPOSIT, &amount_args(1 + rng.below(1000) as i64, 1), ExecOptions::default()),
        };
        s.commit();
        let r = s.wait(p);
        assert!(matches!(r.status, Status::Ok | Status::App | Status::NotFound), "{r:?}");
        n += 1;
    }
    n
}

#[test]
fn duet_mutations_at_every_window_boundary_are_kept() {
    let mut cases = 0;
    for shards_n in [1u16, 3] {
        for window in [1u32, 2, 4] {
            for (pacing, batch) in [(false, 16u32), (true, 1), (true, 16)] {
                for tokens in [0u32, 1] {
                    let d = TestDir::new("duet843-boundary");
                    let budget = 1; // the least: every turn stops early
                    let p = pacer::Config { walk_min: budget, walk_max: budget, walk_ceiling: budget, ..Default::default() };
                    let ckpt = CkptConfig { pacing, batch, window, sync_tokens: tokens, pacer: p };
                    let (mut c, mut shards) = start(&d, shards_n, ckpt);
                    for s in shards.iter_mut() {
                        create(s, 22_000);
                    }
                    let mut rng = Rng(843 + u64::from(window));
                    let mut hits = 0;
                    let mut copies = 0;
                    c.take(|at, done| {
                        let mut orders = Vec::new();
                        for s in shards.iter_mut() {
                            s.begin_checkpoint(at, done.clone());
                            orders.push(s.objects().map(|(id, _)| *id).collect::<Vec<_>>());
                        }
                        drop(done);
                        let mut last_full = vec![u64::MAX; shards.len()];
                        while shards.iter().any(Shard::checkpointing) {
                            for (i, s) in shards.iter_mut().enumerate() {
                                s.step_checkpoint();
                                let g = s.part_gauges();
                                if g.active.ckpt_window_full == 1 && g.latest.ckpt_walk_done != last_full[i] {
                                    last_full[i] = g.latest.ckpt_walk_done;
                                    let k = g.latest.ckpt_walk_done as usize;
                                    hits += hit(s, &orders[i], k, &mut rng);
                                    // As a kill here would leave it.
                                    if copies < 3 {
                                        copies += 1;
                                        let want = all(&shards);
                                        let half = TestDir::new("duet843-half");
                                        common::copy(d.path(), half.path());
                                        assert_eq!(all(&start(&half, shards_n, ckpt).1), want, "copy mid-walk");
                                        break;
                                    }
                                }
                            }
                        }
                    });
                    // After the commit the old log is gone: what the walk wrote is all there is below its start.
                    let want = all(&shards);
                    drop((c, shards));
                    let got = all(&start(&d, shards_n, ckpt).1);
                    assert_eq!(got, want, "shards {shards_n} window {window} pacing {pacing} batch {batch} tokens {tokens}");
                    cases += 1;
                    eprintln!("case shards={shards_n} window={window} pacing={pacing} batch={batch} tokens={tokens} hits={hits} copies={copies}");
                }
            }
        }
    }
    eprintln!("cases {cases}");
}
