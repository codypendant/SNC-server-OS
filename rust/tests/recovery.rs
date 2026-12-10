//! Recovery against damaged logs: torn last flushes (any subset of its blocks reached the disk)
//! must recover a prefix of the log and never refuse; damage anywhere else must refuse (C4).

mod common;

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use common::{Rng, seed};
use snc_core::account::*;
use snc_core::testdir::TestDir;
use snc_core::wal::{self, BLOCK, MAX_FLUSH, Record};
use snc_core::{ExecOptions, Object, ObjectId, OpenError, Shard, init, recover, replay};

type State = HashMap<ObjectId, Object>;

fn last_segment(dir: &Path) -> PathBuf {
    let first = *wal::segments(dir).unwrap().last().unwrap();
    wal::stream_dir(dir).join(format!("{first:016x}.wal"))
}

fn owned(r: &Record) -> (Record<'static>, Vec<u8>) {
    let payload = r.payload.to_vec();
    (Record { payload: &[], ..*r }, payload)
}

/// Every record of the stream, in order.
fn records(dir: &Path) -> Vec<(Record<'static>, Vec<u8>)> {
    let uuid = recover(dir).unwrap().2.uuid;
    let mut v = Vec::new();
    wal::scan(dir, &uuid, |r| v.push(owned(r))).unwrap();
    v
}

fn replay_prefix(recs: &[(Record<'static>, Vec<u8>)]) -> State {
    let mut s = State::new();
    for (r, p) in recs {
        replay(&mut s, &Record { payload: p, ..*r }).unwrap();
    }
    s
}

/// Runs random batches of Account ops, committing each batch; returns the segment bytes after
/// each commit.
fn run(dir: &Path, rng: &mut Rng, commits: usize, segment_bytes: u64) -> Vec<Vec<u8>> {
    init(dir).unwrap();
    let mut s = Shard::open_with(dir, segment_bytes).unwrap();
    let mut ids = Vec::new();
    let mut snaps = Vec::new();
    for _ in 0..commits {
        for _ in 0..1 + rng.below(120) {
            let p = if ids.is_empty() || rng.chance(10) {
                s.create(TYPE_ID, &create_args(rng.below(1000) as i64, rng.next(), &rng.bytes(10), &rng.bytes(20)))
            } else {
                let id = ids[rng.below(ids.len() as u64) as usize];
                s.execute(id, OP_DEPOSIT, &amount_args(1 + rng.below(9) as i64, rng.next()), ExecOptions::default())
            };
            let _ = p;
        }
        s.commit();
        ids = s.objects().map(|(id, _)| *id).collect();
        snaps.push(fs::read(last_segment(dir)).unwrap());
    }
    snaps
}

#[test]
fn a_torn_last_flush_recovers_a_prefix_and_never_refuses() {
    let d = TestDir::new("torn");
    let mut rng = Rng(seed());
    let snaps = run(d.path(), &mut rng, 40, 8 << 20);
    let all = records(d.path());
    let seg = last_segment(d.path());
    let mut counts = vec![0usize];
    for snap in &snaps {
        fs::write(&seg, snap).unwrap();
        counts.push(records(d.path()).len());
    }
    let mut trials = 0;
    for k in 1..snaps.len() {
        let (old, new) = (&snaps[k - 1], &snaps[k]);
        let changed: Vec<usize> =
            (0..new.len() / BLOCK).filter(|b| old[b * BLOCK..][..BLOCK] != new[b * BLOCK..][..BLOCK]).collect();
        for _ in 0..12 {
            let mut img = old.clone();
            for &b in &changed {
                if rng.chance(50) {
                    img[b * BLOCK..][..BLOCK].copy_from_slice(&new[b * BLOCK..][..BLOCK]);
                }
            }
            if rng.chance(30) {
                // A block cut mid-way: only its first sectors reached the disk.
                let b = changed[rng.below(changed.len() as u64) as usize];
                let cut = 512 * (1 + rng.below(7) as usize);
                img[b * BLOCK..][..cut].copy_from_slice(&new[b * BLOCK..][..cut]);
            }
            fs::write(&seg, &img).unwrap();
            let (got, end, _) = recover(d.path()).unwrap_or_else(|e| panic!("commit {k}: refused a torn tail: {e:?}"));
            let n = (end.next_lsn - 1) as usize;
            assert!(counts[k] <= n && n <= counts[k + 1], "commit {k}: recovered {n} records, acked {}", counts[k]);
            assert_eq!(got, replay_prefix(&all[..n]), "commit {k}: state is not the prefix of {n} records");
            trials += 1;
        }
    }
    assert!(trials > 400);
}

fn refuses(dir: &Path) -> bool {
    matches!(recover(dir), Err(OpenError::Corrupt(_)))
}

#[test]
fn damage_before_the_last_flush_window_is_refused() {
    let d = TestDir::new("c4");
    let mut rng = Rng(seed());
    let snaps = run(d.path(), &mut rng, 140, 8 << 20);
    let img = snaps.last().unwrap();
    let used = img.iter().rposition(|&b| b != 0).unwrap();
    assert!(used > MAX_FLUSH + 64 * BLOCK, "log too short for the test: {used}");
    let seg = last_segment(d.path());
    for _ in 0..30 {
        let mut bad = img.clone();
        let at = BLOCK + rng.below((used - MAX_FLUSH - 2 * BLOCK) as u64) as usize;
        if rng.chance(50) {
            bad[at] ^= 1 << rng.below(8);
        } else {
            let b = at / BLOCK * BLOCK;
            bad[b..b + BLOCK].fill(0); // a latent sector error read back as zeros
        }
        if bad == *img {
            continue;
        }
        fs::write(&seg, &bad).unwrap();
        assert!(refuses(d.path()), "damage at {at} not refused");
    }
    fs::write(&seg, img).unwrap();
    assert!(recover(d.path()).is_ok());
}

/// UNRESOLVED (recorded in the PR): without a durable watermark (D-02, open) damage inside the
/// last flush window is indistinguishable from a torn tail, so it is recovered as one, and an
/// acknowledged write there is lost silently. This pins today's behaviour.
#[test]
fn damage_inside_the_last_flush_window_reads_as_a_torn_tail() {
    let d = TestDir::new("window");
    let mut rng = Rng(seed());
    let snaps = run(d.path(), &mut rng, 20, 8 << 20);
    let mut img = snaps.last().unwrap().clone();
    let full = recover(d.path()).unwrap().1.next_lsn;
    img[BLOCK + 100] ^= 1;
    fs::write(last_segment(d.path()), &img).unwrap();
    let (_, end, _) = recover(d.path()).unwrap();
    assert!(end.next_lsn < full);
}

#[test]
fn damage_in_an_older_segment_is_refused_even_in_its_tail() {
    let d = TestDir::new("oldseg");
    let mut rng = Rng(seed());
    run(d.path(), &mut rng, 300, (MAX_FLUSH + BLOCK) as u64);
    let segs = wal::segments(d.path()).unwrap();
    assert!(segs.len() >= 3, "{} segments", segs.len());
    let path = |i: usize| wal::stream_dir(d.path()).join(format!("{:016x}.wal", segs[i]));
    let good = fs::read(path(0)).unwrap();
    let used = good.iter().rposition(|&b| b != 0).unwrap();

    let mut bad = good.clone();
    bad[used - 8] ^= 1; // the last record of a finished segment
    fs::write(path(0), &bad).unwrap();
    assert!(refuses(d.path()), "a lost record at a segment's end leaves a gap before the next");

    bad = good.clone();
    bad[20] ^= 1;
    fs::write(path(0), &bad).unwrap();
    assert!(refuses(d.path()), "damaged header");
    fs::write(path(0), &good).unwrap();

    let middle = fs::read(path(1)).unwrap();
    fs::remove_file(path(1)).unwrap();
    assert!(refuses(d.path()), "missing segment");
    fs::write(path(1), &middle).unwrap();
    assert!(recover(d.path()).is_ok());
}

#[test]
fn replay_is_idempotent() {
    let d = TestDir::new("idem");
    let mut rng = Rng(seed());
    run(d.path(), &mut rng, 30, 8 << 20);
    let all = records(d.path());
    let once = replay_prefix(&all);
    for _ in 0..20 {
        let from = rng.below(all.len() as u64) as usize;
        let mut twice = once.clone();
        for (r, p) in &all[from..] {
            replay(&mut twice, &Record { payload: p, ..*r }).unwrap();
        }
        assert_eq!(twice, once, "suffix from {from} replayed twice");
        let (r, p) = &all[from];
        let mut stale = once.clone();
        replay(&mut stale, &Record { payload: p, ..*r }).unwrap();
        assert_eq!(stale, once, "record {from} replayed over a newer state");
    }
}
