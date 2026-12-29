//! Duet probes for PR 840 (not part of the PR): damaged or older checkpoints after deletion; resurrected segments.
mod common;

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use common::{Rng, copy, crc32c, segment, state};
use snc_core::account::*;
use snc_core::testdir::{TestDir, leases, seg};
use snc_core::wal::segments;
use snc_core::{Checkpointer, ObjectId, OpenError, Shard, Status};

type State = HashMap<ObjectId, (u64, Vec<u8>)>;

fn start(dir: &Path) -> Result<(Checkpointer, Vec<Shard>), OpenError> {
    Shard::start(dir, &leases(), &seg(4 << 20), 1, |_| {}, |_| Box::new(|| {}))
}
fn all(s: &[Shard]) -> State {
    s.iter().flat_map(state).collect()
}
fn work(s: &mut Shard, n: usize, rng: &mut Rng) {
    let ids: Vec<ObjectId> = s.objects().map(|(id, _)| *id).collect();
    let mut w = Vec::new();
    for _ in 0..n {
        w.push(if ids.is_empty() || rng.below(3) == 0 {
            s.create(TYPE_ID, &create_args(0, 1, b"a@b", b"n"))
        } else {
            s.execute(ids[rng.below(ids.len() as u64) as usize], OP_DEPOSIT, &amount_args(1, 1), Default::default())
        });
    }
    s.commit();
    for p in w {
        assert!(matches!(s.wait(p).status, Status::Ok | Status::App));
    }
}
fn ckdir(d: &Path) -> PathBuf {
    let mut v: Vec<_> = fs::read_dir(d.join("ckpt")).unwrap().map(|e| e.unwrap().path()).collect();
    v.sort();
    v.pop().unwrap()
}
fn outcome(d: &Path, want: &State) -> String {
    match start(d) {
        Err(e) => format!("REFUSED {e:?}"),
        Ok((_, s)) if all(&s) == *want => "OK same".into(),
        Ok((_, s)) => format!("STARTED WITH DIFFERENT STATE ({} objects vs {})", all(&s).len(), want.len()),
    }
}

/// Base: five segments, a checkpoint that deletes the first four. Returns (want, old ckpt dir copy, old superblocks).
fn base(d: &Path, keep: &Path) -> (State, Vec<u64>) {
    let mut rng = Rng(7);
    for _ in 0..5 {
        work(&mut start(d).unwrap().1[0], 300, &mut rng);
    }
    copy(d, keep); // before the deleting checkpoint: old ckpt, old superblock, all segments
    let old = segments(d, 0).unwrap();
    let (mut ck, mut sh) = start(d).unwrap();
    work(&mut sh[0], 300, &mut rng);
    let (_, deleted) = ck.take_from(&mut sh);
    work(&mut sh[0], 50, &mut rng);
    let want = all(&sh);
    drop((ck, sh));
    println!("deleted {deleted}, before {:?} after {:?}", old, segments(d, 0).unwrap());
    (want, old)
}

#[test]
fn duet_damaged_or_older_checkpoint_after_deletion() {
    let (b, keep, d) = (TestDir::new("p-base"), TestDir::new("p-keep"), TestDir::new("p"));
    let (want, old) = base(b.path(), keep.path());
    let d = d.path();
    let mut report = Vec::new();
    let mut case = |name: &str, f: &dyn Fn(&Path)| {
        copy(b.path(), d);
        f(d);
        report.push(format!("{name}: {}", outcome(d, &want)));
    };
    case("control", &|_| {});
    case("part byte flipped", &|d| {
        let p = ckdir(d).join(fs::read_dir(ckdir(d)).unwrap().map(|e| e.unwrap().file_name()).find(|n| n != "manifest").unwrap());
        let mut x = fs::read(&p).unwrap();
        let n = x.len() - 10;
        x[n] ^= 1;
        fs::write(&p, x).unwrap();
    });
    case("part truncated by one record", &|d| {
        let p = ckdir(d).join(fs::read_dir(ckdir(d)).unwrap().map(|e| e.unwrap().file_name()).find(|n| n != "manifest").unwrap());
        let x = fs::read(&p).unwrap();
        fs::write(&p, &x[..x.len() - 1]).unwrap();
    });
    case("manifest byte flipped", &|d| {
        let p = ckdir(d).join("manifest");
        let mut x = fs::read(&p).unwrap();
        x[100] ^= 1;
        fs::write(&p, x).unwrap();
    });
    case("checkpoint dir removed", &|d| fs::remove_dir_all(ckdir(d)).unwrap());
    case("stale N-1 checkpoint dir back under ckpt/", &|d| {
        let old = ckdir(keep.path());
        copy(&old, &d.join("ckpt").join(old.file_name().unwrap()));
    });
    case("old superblocks + old ckpt back, log deleted", &|d| {
        for f in ["superblock.a", "superblock.b"] {
            fs::copy(keep.path().join(f), d.join(f)).unwrap();
        }
        let old = ckdir(keep.path());
        copy(&old, &d.join("ckpt").join(old.file_name().unwrap()));
    });
    for delta in [1i64, 50, -1, -100000] {
        case(&format!("manifest start_lsn forged {delta:+} (crc fixed)"), &|d| {
            let p = ckdir(d).join("manifest");
            let mut x = fs::read(&p).unwrap();
            let at = 8238;
            let v = u64::from_le_bytes(x[at..at + 8].try_into().unwrap());
            let nv = (v as i64 + delta).max(1) as u64;
            x[at..at + 8].copy_from_slice(&nv.to_le_bytes());
            let n = x.len() - 4;
            let c = crc32c(&x[..n]);
            x[n..].copy_from_slice(&c.to_le_bytes());
            fs::write(&p, x).unwrap();
        });
    }
    // Resurrected deleted segments (a power cut that drops removals of C++, which syncs once per stream).
    let gone: Vec<u64> = old.iter().copied().filter(|f| !segments(b.path(), 0).unwrap().contains(f)).collect();
    for mask in 1u32..(1 << gone.len()) {
        case(&format!("deleted segments back {mask:04b}"), &|d| {
            for (i, f) in gone.iter().enumerate() {
                if mask & (1 << i) != 0 {
                    fs::copy(segment(keep.path(), 0, *f), segment(d, 0, *f)).unwrap();
                }
            }
        });
    }
    // The segment the checkpoint starts in gone / its header damaged.
    case("first kept segment removed", &|d| {
        let f = segments(d, 0).unwrap()[0];
        fs::remove_file(segment(d, 0, f)).unwrap();
    });
    case("first kept segment header byte flipped", &|d| {
        let f = segments(d, 0).unwrap()[0];
        let p = segment(d, 0, f);
        let mut x = fs::read(&p).unwrap();
        x[20] ^= 1;
        fs::write(&p, x).unwrap();
    });
    for r in &report {
        println!("CASE {r}");
    }
    let bad: Vec<_> = report.iter().filter(|r| !r.contains("forged +") && (r.contains("DIFFERENT") || (r.contains("segments back") && !r.contains("OK same")) || (r.starts_with("control") && !r.contains("OK")))).collect();
    assert!(bad.is_empty(), "{bad:#?}");
}

fn spare_named(d: &Path, first: u64) {
    let newest = *segments(d, 0).unwrap().last().unwrap();
    let mut b = fs::read(segment(d, 0, newest)).unwrap();
    b.truncate(4096);
    b.resize(4 << 20, 0);
    b[24..32].copy_from_slice(&first.to_le_bytes());
    b[12..16].fill(0);
    let c = crc32c(&b[..48]);
    b[12..16].copy_from_slice(&c.to_le_bytes());
    fs::write(snc_core::wal::stream_dir(d, 0).join("spare.tmp"), b).unwrap();
}

#[test]
fn duet_spares_naming_odd_lsns() {
    let (b, keep, d) = (TestDir::new("q-base"), TestDir::new("q-keep"), TestDir::new("q"));
    let (want, _) = base(b.path(), keep.path());
    let d = d.path();
    let newest = *segments(b.path(), 0).unwrap().last().unwrap();
    for (name, first) in [("below every segment", 2u64), ("one past newest first", newest + 1), ("far ahead", newest + 100000)] {
        copy(b.path(), d);
        spare_named(d, first);
        let r = outcome(d, &want);
        println!("SPARE {name} ({first}): {r}; segments after: {:?}", segments(d, 0).unwrap());
        if r.contains("OK") {
            let r2 = outcome(d, &want);
            println!("SPARE {name} second start: {r2}; segments after: {:?}", segments(d, 0).unwrap());
        }
    }
}
