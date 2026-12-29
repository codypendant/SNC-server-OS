//! What a checkpoint may take from the clients: time in a turn (docs/S2_PACING.md), writes under way
//! (docs/S3_WRITEBACK.md) and last syncs (docs/S4_SYNC_TOKENS.md).

mod common;

use std::sync::atomic::Ordering::Relaxed;
use std::thread;
use std::time::{Duration, Instant};

use common::{Rng, state};
use snc_core::account::{OP_DEPOSIT, TYPE_ID, amount_args, create_args};
use snc_core::testdir::{TestDir, leases, seg};
use snc_core::{Checkpointer, CkptConfig, Config, ExecOptions, ObjectId, PartGauges, Shard, Status, pacer};

const MIN: u64 = 60_000_000_000;

fn start(d: &TestDir, shards: u16, ckpt: CkptConfig) -> (Checkpointer, Vec<Shard>) {
    let cfg = Config { ckpt, ..seg(64 << 20) };
    Shard::start(d.path(), &leases(), &cfg, shards, |_| {}, |_| Box::new(|| {})).unwrap()
}

/// A budget that never changes.
fn fixed(ns: u64) -> pacer::Config {
    pacer::Config { walk_min: ns, walk_max: ns, walk_ceiling: ns, ..pacer::Config::default() }
}

fn create(s: &mut Shard, n: usize) -> Vec<ObjectId> {
    let made: Vec<_> = (0..n).map(|_| s.create(TYPE_ID, &create_args(0, 1, b"a@b", b"n"))).collect();
    s.commit();
    let one = |p| {
        let r = s.wait(p);
        assert_eq!(r.status, Status::Ok);
        r.id
    };
    made.into_iter().map(one).collect()
}

fn finish(shards: &mut [Shard], mut each: impl FnMut(&mut Shard)) {
    while shards.iter().any(Shard::checkpointing) {
        for s in shards.iter_mut() {
            s.step_checkpoint();
            each(s);
        }
    }
}

#[test]
fn a_step_visits_what_its_budget_allows_and_the_walk_visits_all() {
    const N: u64 = 5000;
    let cases = [
        ((true, 16, 1), N.div_ceil(16), 16),
        ((true, 64, 1), N.div_ceil(64), 64),
        ((false, 16, 1), N.div_ceil(256), 256),
        ((true, 16, MIN), 1, N),
    ];
    for ((pacing, batch, budget), steps, most) in cases {
        let d = TestDir::new("pace-step");
        let ckpt = CkptConfig { pacing, batch, pacer: fixed(budget), ..CkptConfig::default() };
        let (mut c, mut shards) = start(&d, 1, ckpt);
        create(&mut shards[0], N as usize);
        let (objects, _) = c.take_from(&mut shards);
        let g = shards[0].part_gauges();
        assert_eq!((objects, g.latest.ckpt_walk_done, g.latest.ckpt_objects), (N, N, N));
        assert_eq!((g.latest.ckpt_walk_steps, g.latest.ckpt_step_max_objects), (steps, most), "{pacing} {batch}");
        let a = &g.always;
        assert_eq!((a.ckpt_completed, a.ckpt_last_result, a.ckpt_pacing), (2, 1, pacing.into()));
        assert_eq!(g.active.each().map(|v| v.1).sum::<u64>(), 0, "{:?}", g.active);
    }
}

/// The walk of about 6 MiB, with no more under way than the window has, and the rest of the time held up by it.
#[test]
fn the_window_bounds_the_writes_and_the_memory() {
    for window in [1, 3] {
        let d = TestDir::new("pace-window");
        let ckpt = CkptConfig { window, pacer: fixed(MIN), ..CkptConfig::default() };
        let (mut c, mut shards) = start(&d, 1, ckpt);
        create(&mut shards[0], 24_000);
        let want = state(&shards[0]);
        let mut most = 0;
        let (objects, _) = c.take(|at, done| {
            shards[0].begin_checkpoint(at, done);
            let part = at.part(0);
            finish(&mut shards, |s| {
                let g = s.part_gauges();
                // A chunk counts, and its room is free again, only once it is written.
                let file = std::fs::metadata(&part).map_or(0, |m| m.len());
                assert!(file >= g.active.ckpt_phase.min(1) * g.latest.ckpt_bytes_written, "{file}: {g:?}");
                most = most.max(g.active.ckpt_writes_inflight);
                assert_eq!(
                    g.active.ckpt_writes_inflight == 0,
                    g.latest.ckpt_bytes_issued == g.latest.ckpt_bytes_written
                );
            });
        });
        assert_eq!(objects, 24_000, "each once");
        let PartGauges { latest: l, always: a, .. } = *shards[0].part_gauges();
        assert!(most == l.ckpt_writes_inflight_peak && most == u64::from(window), "{most} of {window}: {l:?}");
        assert!(l.ckpt_chunks >= 6 && l.ckpt_window_full_steps > 0, "{l:?}");
        // One being filled, those under way, and one to use again.
        assert!(l.ckpt_buf_bytes_peak <= (u64::from(window) + 2) * ((1 << 20) + (64 << 10)), "{l:?}");
        let slow = l.ckpt_write_lat_lt10ms + l.ckpt_write_lat_lt100ms + l.ckpt_write_lat_ge100ms;
        assert_eq!(l.ckpt_write_lat_lt1ms + slow, l.ckpt_chunks);
        assert_eq!((a.ckpt_window, a.ckpt_io_dsync), (window.into(), 1));
        drop((c, shards));
        assert_eq!(state(&start(&d, 1, ckpt).1[0]), want);
    }
}

#[test]
fn no_more_parts_sync_at_once_than_there_are_tokens() {
    const SHARDS: u16 = 6;
    for tokens in [0, 1, 2] {
        let d = TestDir::new("pace-tokens");
        let (mut c, mut shards) = start(&d, SHARDS, CkptConfig { sync_tokens: tokens, ..CkptConfig::default() });
        for round in 1..=3 {
            shards.iter_mut().for_each(|s| drop(create(s, 500)));
            let t = shards[0].progress().tokens.clone();
            c.take(|at, done| {
                shards.iter_mut().for_each(|s| s.begin_checkpoint(at, done.clone()));
                drop(done);
                while shards.iter().any(Shard::checkpointing) {
                    shards.iter_mut().for_each(|s| {
                        s.step_checkpoint();
                    });
                    // Whoever syncs holds one until it is done.
                    let syncing = shards.iter().filter(|s| s.part_gauges().active.ckpt_sync_state == 2).count() as u64;
                    assert!(t.now().0 == syncing && (tokens == 0 || syncing <= tokens.into()), "{t:?}");
                }
            });
            let all = (round + 1) * u64::from(SHARDS); // the first was the start's
            assert_eq!([&t.requests, &t.grants, &t.releases].map(|n| n.load(Relaxed)), [all; 3]);
            assert_eq!((t.now(), t.inflight.load(Relaxed)), ((0, 0), 0));
            let peak = t.inflight_peak.load(Relaxed);
            assert!(peak >= 1 && (tokens == 0 || peak <= tokens.into()), "{peak} of {tokens}");
            let mut last: Vec<u64> = shards.iter().map(|s| s.part_gauges().always.ckpt_token_ticket).collect();
            last.sort_unstable();
            assert_eq!(last, (all - u64::from(SHARDS) + 1..=all).collect::<Vec<_>>());
        }
    }
}

/// Clients change what the walk has visited and what it has not, and are answered while it is under way; then the
/// process is gone, before the checkpoint counts and after it.
#[test]
fn clients_are_served_during_the_walk_and_nothing_of_theirs_is_lost() {
    const N: usize = 20_000;
    let ckpt = CkptConfig { pacer: fixed(1), ..CkptConfig::default() };
    let d = TestDir::new("pace-clients");
    let (mut c, mut shards) = start(&d, 1, ckpt);
    let ids = create(&mut shards[0], N);
    let mut rng = Rng(7);
    let mut served = 0;
    let mut work = |s: &mut Shard| {
        let id = ids[rng.below(N as u64) as usize];
        let p = match rng.below(8) {
            0 => s.create(TYPE_ID, &create_args(0, 1, b"a@b", b"n")),
            1 => s.delete(id, ExecOptions::default()),
            _ => s.execute(id, OP_DEPOSIT, &amount_args(1, 1), ExecOptions::default()),
        };
        assert!(matches!(s.wait(p).status, Status::Ok | Status::App | Status::NotFound));
        served += u64::from(s.part_gauges().active.ckpt_phase_since_ns != 0);
    };
    c.take(|at, done| {
        shards[0].begin_checkpoint(at, done);
        for _ in 0..N / 32 {
            shards[0].step_checkpoint();
            work(&mut shards[0]);
        }
        assert!(shards[0].part_gauges().latest.ckpt_walk_done < N as u64);
        // As a crash here would leave it.
        let half = TestDir::new("pace-half");
        common::copy(d.path(), half.path());
        assert_eq!(state(&start(&half, 1, ckpt).1[0]), state(&shards[0]));
        finish(&mut shards, &mut work);
    });
    assert!(served >= N as u64 / 16, "{served}");
    let want = state(&shards[0]);
    drop((c, shards));
    assert_eq!(state(&start(&d, 1, ckpt).1[0]), want);
}

/// A checkpoint that cannot end, because its last record is not durable.
#[test]
fn a_late_checkpoint_says_so_and_still_ends() {
    let ms = |n: u64| n * 1_000_000;
    let times = pacer::Config { target: ms(20), max_age: ms(80), warn: 50, ..pacer::Config::default() };
    let d = TestDir::new("pace-late");
    let (mut c, mut shards) = start(&d, 1, CkptConfig { pacer: times, ..CkptConfig::default() });
    let mut seen = Vec::new();
    c.take(|at, done| {
        let s = &mut shards[0];
        let from = Instant::now();
        s.begin_checkpoint(at, done);
        let _ = s.create(TYPE_ID, &create_args(0, 1, b"a@b", b"n")); // behind its start, before the end of its walk
        while seen.last() != Some(&(1, 2)) || s.part_gauges().active.ckpt_phase != 4 {
            assert!(s.checkpointing() && from.elapsed() < Duration::from_secs(30), "{seen:?}");
            s.step_checkpoint();
            let a = &s.part_gauges().active;
            let now = (a.ckpt_past_target, a.ckpt_age_state);
            if seen.last() != Some(&now) {
                assert!(seen.last().is_none_or(|last| *last < now), "{seen:?}, then {now:?}");
                seen.push(now);
                let since = [ms(0), ms(20), ms(40), ms(80)][(now.0 + now.1) as usize];
                assert!(from.elapsed() >= Duration::from_nanos(since));
            }
            thread::yield_now();
        }
        s.commit();
        finish(&mut shards, |_| {});
    });
    let g = shards[0].part_gauges();
    let a = &g.always;
    assert_eq!((a.ckpt_past_target_count, a.ckpt_degraded_count, a.ckpt_completed), (1, 1, 2));
    assert_eq!((g.active.ckpt_past_target, g.active.ckpt_age_state), (0, 0));
}
