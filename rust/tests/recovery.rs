//! Recovery against damaged logs: torn last flushes (any subset of its blocks reached the disk)
//! must recover a prefix of the log and never refuse; damage anywhere else must refuse (C4).

mod common;

use std::fs;
use std::path::{Path, PathBuf};

use common::{Rng, crc32c, seed};
use snc_core::account::*;
use snc_core::testdir::{TestDir, leases, seg, snapshot};
use snc_core::wal::{self, BLOCK, MAX_FLUSH, Record};
use snc_core::{Durability, ExecOptions, IdMap, Object, ObjectId, OpenError, Shard, init, recover, replay};

type State = IdMap<Object>;

fn last_segment(dir: &Path) -> PathBuf {
    let first = *wal::segments(dir, 0).unwrap().last().unwrap();
    wal::stream_dir(dir, 0).join(format!("{first:016x}.wal"))
}

fn owned(r: &Record) -> (Record<'static>, Vec<u8>) {
    let payload = r.payload.to_vec();
    (Record { payload: &[], ..*r }, payload)
}

/// Every record of the stream, in order.
fn records(dir: &Path) -> Vec<(Record<'static>, Vec<u8>)> {
    let uuid = recover(dir).unwrap().2.uuid;
    let mut v = Vec::new();
    wal::scan(dir, 0, &uuid, |r| v.push(owned(r))).unwrap();
    v
}

fn replay_prefix(recs: &[(Record<'static>, Vec<u8>)]) -> State {
    let mut s = State::default();
    for (r, p) in recs {
        replay(&mut s, &Record { payload: p, ..*r }).unwrap();
    }
    s
}

/// Runs random batches of Account ops, committing each batch; returns the segment bytes after
/// each commit.
fn run(dir: &Path, rng: &mut Rng, commits: usize, segment_bytes: u64) -> Vec<Vec<u8>> {
    init(dir, &leases()).unwrap();
    let mut s = Shard::open_with(dir, &leases(), &seg(segment_bytes)).unwrap();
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
            let n = (end[0].next_lsn - 1) as usize;
            assert!(counts[k] <= n && n <= counts[k + 1], "commit {k}: recovered {n} records, acked {}", counts[k]);
            assert_eq!(got, replay_prefix(&all[..n]), "commit {k}: state is not the prefix of {n} records");
            trials += 1;
        }
    }
    assert!(trials > 400);
}

/// 5.9 MiB of records that wait for one commit; the object and how many.
fn backlog(dir: &Path) -> (ObjectId, u64) {
    init(dir, &leases()).unwrap();
    let mut s = Shard::open_with(dir, &leases(), &seg(16 << 20)).unwrap();
    let made = s.create(TYPE_ID, &create_args(0, 1, b"a@b", b"n"));
    let id = s.wait(made).id;
    let applied = ExecOptions { durability: Durability::Applied, ..Default::default() };
    let n = 24_000;
    for i in 0..n {
        let p = s.execute(id, OP_DEPOSIT, &amount_args(1, 1), applied);
        assert_eq!(s.ready(p).unwrap().version, i + 2);
    }
    s.commit();
    (id, n)
}

/// Requests that do not wait can pile up more than one flush may hold: it takes several, each within the window.
#[test]
fn a_large_backlog_is_flushed_in_parts() {
    let d = TestDir::new("backlog");
    let (id, n) = backlog(d.path());
    assert_eq!(recover(d.path()).unwrap().0[&id].version, n + 1);

    let path = last_segment(d.path());
    let whole = fs::read(&path).unwrap();
    let used = whole.iter().rposition(|&b| b != 0).unwrap();
    let last = frame_before(&whole, frame_before(&whole, used) - 8) / BLOCK * BLOCK;
    assert!(last > 4 << 20 && used - last < MAX_FLUSH, "the last flush: {last} to {used}");
    for torn in [last, last + BLOCK, used / BLOCK * BLOCK] {
        let mut b = whole.clone();
        b[torn..torn + BLOCK].fill(0);
        fs::write(&path, &b).unwrap();
        let (got, end, _) = recover(d.path()).unwrap_or_else(|e| panic!("torn at {torn}: {e:?}"));
        assert_eq!(got[&id].version, end[0].next_lsn - 1);
    }
}

/// With every frame damaged no frame says that records are missing. The records themselves do,
/// further on than one flush reaches.
#[test]
fn records_beyond_the_window_are_refused_without_a_frame() {
    let d = TestDir::new("window");
    backlog(d.path());
    let path = last_segment(d.path());
    let mut b = fs::read(&path).unwrap();
    let frames: Vec<_> = (0..b.len() - 72).step_by(8).filter(|&at| is_frame(&b, at)).collect();
    assert!(frames.len() > 4, "several flushes: {frames:?}");
    for at in frames {
        b[at + 40] ^= 1;
    }
    fs::write(&path, &b).unwrap();
    assert!(refuses(d.path()));
    // Nothing but one record: past the window it refuses, within it, it may be what is left of a torn flush.
    let (_, len) = wal::decode(&b[BLOCK + 72..]).unwrap();
    let record = b[BLOCK + 72..][..len].to_vec();
    for (at, refused) in [(BLOCK + MAX_FLUSH - 8, false), (BLOCK + MAX_FLUSH, true)] {
        b[BLOCK..].fill(0);
        b[at..at + len].copy_from_slice(&record);
        fs::write(&path, &b).unwrap();
        assert_eq!(refuses(d.path()), refused, "{at}");
    }
}

fn refuses(dir: &Path) -> bool {
    matches!(recover(dir), Err(OpenError::Storage(_)))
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

#[test]
fn damage_before_the_last_flush_is_refused() {
    let d = TestDir::new("c4");
    let mut rng = Rng(seed());
    let snaps = run(d.path(), &mut rng, 140, 8 << 20);
    let img = snaps.last().unwrap();
    let used = img.iter().rposition(|&b| b != 0).unwrap();
    // The last flush proves what came before it, up to the closing frame of the flush before.
    let last = (0..2).fold(frame_before(img, used), |at, _| frame_before(img, at - 8));
    assert!(last > 64 * BLOCK, "log too short for the test: {used}");
    let seg = last_segment(d.path());
    for _ in 0..30 {
        let mut bad = img.clone();
        let at = BLOCK + rng.below((last - BLOCK) as u64) as usize;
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

/// A flush frame: type 6, 72 bytes.
fn is_frame(b: &[u8], at: usize) -> bool {
    b[at + 4..at + 8] == 72u32.to_le_bytes() && b[at + 16..at + 18] == 6u16.to_le_bytes()
}

/// Offset of the last flush frame at or before `before`.
fn frame_before(b: &[u8], before: usize) -> usize {
    (0..=before & !7).rev().step_by(8).find(|&at| is_frame(b, at)).unwrap()
}

/// Damage inside an earlier flush of the window is refused: a later flush's frames show its
/// records were acknowledged (AFR-D-02). UNRESOLVED, the stated residual (design 5.3, U-a):
/// damage inside the newest flush leaves no later frame, so one copy reads it as a torn tail and
/// an acknowledged write there is lost silently. This pins that behaviour.
#[test]
fn damage_inside_the_last_flush_window_reads_as_a_torn_tail() {
    let d = TestDir::new("window");
    let mut rng = Rng(seed());
    let snaps = run(d.path(), &mut rng, 20, 8 << 20);
    let img = snaps.last().unwrap().clone();
    let full = recover(d.path()).unwrap().1[0].next_lsn;
    let mut bad = img.clone();
    bad[BLOCK + 100] ^= 1;
    fs::write(last_segment(d.path()), &bad).unwrap();
    assert!(refuses(d.path()), "damage in the first of several flushes");
    let used = img.iter().rposition(|&b| b != 0).unwrap();
    let opening = frame_before(&img, frame_before(&img, used) - 8);
    let mut bad = img.clone();
    bad[opening + 72 + 9] ^= 1;
    fs::write(last_segment(d.path()), &bad).unwrap();
    let (_, end, _) = recover(d.path()).unwrap();
    assert!(end[0].next_lsn < full);
}

/// Sets bytes of the segment header and reseals its CRC.
fn reseal_header(img: &mut [u8], at: usize, v: &[u8]) {
    img[at..at + v.len()].copy_from_slice(v);
    img[12..16].fill(0);
    let crc = crc32c(&img[..48]);
    img[12..16].copy_from_slice(&crc.to_le_bytes());
}

/// The rule counts only frames of this segment: under another nonce they prove nothing, and
/// the same damage reads as a torn tail.
#[test]
fn frames_of_another_nonce_are_ignored() {
    let d = TestDir::new("nonce");
    let mut rng = Rng(seed());
    let snaps = run(d.path(), &mut rng, 20, 8 << 20);
    let mut bad = snaps.last().unwrap().clone();
    bad[BLOCK + 100] ^= 1;
    fs::write(last_segment(d.path()), &bad).unwrap();
    assert!(refuses(d.path()));
    let other = u64::from_le_bytes(bad[16..24].try_into().unwrap()) ^ 1;
    reseal_header(&mut bad, 16, &other.to_le_bytes());
    fs::write(last_segment(d.path()), &bad).unwrap();
    assert!(recover(d.path()).is_ok());
}

/// A frame with last < first (no flush writes one) proves nothing.
#[test]
fn a_frame_with_last_below_first_is_ignored() {
    let d = TestDir::new("lastfirst");
    let mut rng = Rng(seed());
    let mut img = run(d.path(), &mut rng, 20, 8 << 20).pop().unwrap();
    let used = img.iter().rposition(|&b| b != 0).unwrap();
    let at = (used + BLOCK) / BLOCK * BLOCK + BLOCK;
    let first = recover(d.path()).unwrap().1[0].next_lsn + 5;
    let f = &mut img[at..at + 72];
    f[4..8].copy_from_slice(&72u32.to_le_bytes());
    f[8..16].copy_from_slice(&first.to_le_bytes());
    f[16..18].copy_from_slice(&6u16.to_le_bytes());
    f[52..56].copy_from_slice(&16u32.to_le_bytes());
    f[56..64].copy_from_slice(&(first - 1).to_le_bytes());
    let nonce: [u8; 8] = img[16..24].try_into().unwrap();
    img[at + 64..at + 72].copy_from_slice(&nonce);
    let crc = crc32c(&img[at + 4..at + 72]);
    img[at..at + 4].copy_from_slice(&crc.to_le_bytes());
    fs::write(last_segment(d.path()), &img).unwrap();
    assert!(recover(d.path()).is_ok());
}

#[test]
fn a_segment_of_another_format_is_refused_by_name() {
    let d = TestDir::new("fmt");
    let mut rng = Rng(seed());
    let mut img = run(d.path(), &mut rng, 3, 8 << 20).pop().unwrap();
    reseal_header(&mut img, 8, &1u16.to_le_bytes());
    fs::write(last_segment(d.path()), &img).unwrap();
    match recover(d.path()) {
        Err(OpenError::Storage(m)) => assert!(m.contains("format 1, this build reads only 3"), "{m}"),
        r => panic!("{:?}", r.map(|_| ())),
    }
}

#[test]
fn damage_in_an_older_segment_is_refused_even_in_its_tail() {
    let d = TestDir::new("oldseg");
    let mut rng = Rng(seed());
    run(d.path(), &mut rng, 300, (MAX_FLUSH + BLOCK) as u64);
    let segs = wal::segments(d.path(), 0).unwrap();
    assert!(segs.len() >= 3, "{} segments", segs.len());
    let path = |i: usize| wal::stream_dir(d.path(), 0).join(format!("{:016x}.wal", segs[i]));
    let good = fs::read(path(0)).unwrap();
    let used = good.iter().rposition(|&b| b != 0).unwrap();

    let mut bad = good.clone();
    bad[frame_before(&good, used) - 8] ^= 1; // the last record of a finished segment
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

/// The walk reads the zeroed rest of a one-block flush as padding, steps over the newest flush's
/// opening frame and stops at its torn record: that frame, the only one left past the end, still
/// refuses (Codex on PR 577, the C++ twin of this rule).
#[test]
fn an_opening_frame_the_walk_stepped_over_still_refuses() {
    let d = TestDir::new("stepped");
    let mut rng = Rng(seed());
    init(d.path(), &leases()).unwrap();
    let mut s = Shard::open_with(d.path(), &leases(), &seg(8 << 20)).unwrap();
    let _ = s.create(TYPE_ID, &create_args(5, rng.next(), b"a@b", b"n"));
    s.commit();
    let id = *s.objects().next().unwrap().0;
    for _ in 0..2 {
        let _ = s.execute(id, OP_DEPOSIT, &amount_args(1, rng.next()), ExecOptions::default());
        s.commit();
    }
    drop(s);
    let img = fs::read(last_segment(d.path())).unwrap();
    let used = img.iter().rposition(|&b| b != 0).unwrap();
    let closing = frame_before(&img, used);
    let newest = frame_before(&img, closing - 8);
    let prev = frame_before(&img, frame_before(&img, newest - 8) - 8);
    assert_eq!(newest - prev, BLOCK, "each flush fits one block");
    let mut bad = img.clone();
    bad[prev + 72..newest].fill(0);
    bad[newest + 72 + 9] ^= 1;
    bad[closing..closing + 72].fill(0);
    fs::write(last_segment(d.path()), &bad).unwrap();
    assert!(refuses(d.path()));
    // Control: the newest flush torn alone is a torn tail.
    let mut torn = img.clone();
    torn[newest + 72 + 9] ^= 1;
    fs::write(last_segment(d.path()), &torn).unwrap();
    assert!(recover(d.path()).is_ok());
}

#[test]
fn an_unknown_name_in_the_wal_is_refused_not_skipped() {
    let d = TestDir::new("names");
    init(d.path(), &leases()).unwrap();
    let mut s = Shard::open(d.path(), &leases()).unwrap();
    let _ = s.create(TYPE_ID, &create_args(5, 1, b"a@b", b"n"));
    s.commit();
    drop(s);
    let seg = last_segment(d.path());
    let stream = wal::stream_dir(d.path(), 0);
    for name in [
        "junk.wal",
        "+000000000000001.wal",
        "000000000000000A.wal",
        "1.wal",
        "0000000000000001",
        "0000000000000001.wal.bak",
        "spare.tmp",
    ] {
        let to = stream.join(name);
        fs::rename(&seg, &to).unwrap();
        assert!(refuses(d.path()), "{name}");
        assert!(Shard::open(d.path(), &leases()).is_err(), "{name}");
        fs::rename(&to, &seg).unwrap();
    }
    // Its name lost and its header too: the records behind it are still there.
    let whole = fs::read(&seg).unwrap();
    let mut headless = whole.clone();
    headless[..BLOCK].fill(0);
    fs::remove_file(&seg).unwrap();
    fs::write(stream.join("spare.tmp"), headless).unwrap();
    assert!(refuses(d.path()));
    assert!(Shard::open(d.path(), &leases()).is_err());
    fs::remove_file(stream.join("spare.tmp")).unwrap();
    fs::create_dir(stream.join("spare.tmp")).unwrap();
    assert!(refuses(d.path()));
    fs::remove_dir(stream.join("spare.tmp")).unwrap();
    let mut late = vec![0u8; 3 << 20];
    *late.last_mut().unwrap() = 1;
    fs::write(stream.join("spare.tmp"), late).unwrap();
    assert!(refuses(d.path()));
    fs::write(&seg, whole).unwrap();
    fs::write(stream.join("spare.tmp"), vec![0u8; 2 * BLOCK]).unwrap(); // a C++ spare not taken yet
    assert_eq!(recover(d.path()).unwrap().0.len(), 1);
    let mut taken = fs::read(&seg).unwrap()[..BLOCK].to_vec(); // its header can show that a segment is missing
    taken.resize(2 * BLOCK, 0);
    fs::write(stream.join("spare.tmp"), taken).unwrap();
    assert!(refuses(d.path()));
    fs::remove_file(stream.join("spare.tmp")).unwrap();
    for name in ["s01", "s-01", "s0001", "s70000", "x"] {
        let other = d.path().join("wal").join(name);
        fs::create_dir(&other).unwrap();
        assert!(refuses(d.path()), "{name}");
        fs::remove_dir(&other).unwrap();
    }
    assert_eq!(Shard::open(d.path(), &leases()).unwrap().objects().count(), 1);
}

/// As C++ does (test_io_fence.cpp): a link would lead to a log another engine may hold the lock of.
#[test]
fn a_wal_entry_that_is_not_a_plain_file_or_directory_is_refused() {
    let d = TestDir::new("links");
    init(d.path(), &leases()).unwrap();
    let mut s = Shard::open(d.path(), &leases()).unwrap();
    let _ = s.create(TYPE_ID, &create_args(5, 1, b"a@b", b"n"));
    s.commit();
    drop(s);
    let (seg, away) = (last_segment(d.path()), TestDir::new("links-away"));
    let stream = wal::stream_dir(d.path(), 0);
    for p in [&seg, &stream, &d.path().join("wal")] {
        fs::rename(p, away.path()).unwrap();
        std::os::unix::fs::symlink(away.path(), p).unwrap();
        let before = snapshot(d.path());
        assert!(refuses(d.path()), "{}", p.display());
        assert!(Shard::open(d.path(), &leases()).is_err(), "{}", p.display());
        assert!(before == snapshot(d.path()), "{}", p.display());
        fs::remove_file(p).unwrap();
        fs::rename(away.path(), p).unwrap();
    }
    let socket = stream.join("00000000000000ff.wal");
    let _listener = std::os::unix::net::UnixListener::bind(away.path()).unwrap();
    fs::rename(away.path(), &socket).unwrap();
    for e in [recover(d.path()).err(), Shard::open(d.path(), &leases()).err()] {
        let e = format!("{e:?}"); // named, not just opened in vain
        assert!(e.contains("not a regular file"), "{e}");
    }
    fs::remove_file(socket).unwrap();
    assert_eq!(recover(d.path()).unwrap().0.len(), 1);
}

#[test]
fn an_unfinished_init_never_reaches_through_a_link() {
    for (link, below) in [("wal", "s000"), ("wal/s000", "")] {
        let (d, away) = (TestDir::new("init-link"), TestDir::new("init-away"));
        fs::create_dir_all(away.path().join(below)).unwrap();
        fs::create_dir_all(d.path().join(link).parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(away.path(), d.path().join(link)).unwrap();
        assert!(matches!(init(d.path(), &leases()), Err(OpenError::AlreadyInitialized)), "{link}");
        assert!(away.path().join(below).is_dir(), "{link}");
    }
}

/// C++ sets a flag on every record of an atomic group but the last.
#[test]
fn a_whole_record_this_build_cannot_read_is_refused_not_dropped() {
    let d = TestDir::new("flags");
    init(d.path(), &leases()).unwrap();
    let mut s = Shard::open(d.path(), &leases()).unwrap();
    for i in 0..2 {
        let _ = s.create(TYPE_ID, &create_args(5, 1, format!("{i}@b").as_bytes(), b"n"));
    }
    s.commit();
    drop(s);
    let seg = last_segment(d.path());
    let img = fs::read(&seg).unwrap();
    let at = (BLOCK..).step_by(8).find(|&at| wal::decode(&img[at..]).is_some()).unwrap();
    let len = wal::decode(&img[at..]).unwrap().1;
    let set = |b: &mut [u8], at: usize, field: usize, v: u8| {
        b[at + field] = v;
        let crc = crc32c(&b[at + 4..at + len]);
        b[at..at + 4].copy_from_slice(&crc.to_le_bytes());
    };
    let mut cut = img.clone(); // a group without its last record: the log ends before it
    set(&mut cut, at, 18, 1);
    set(&mut cut, at + len, 18, 1);
    fs::write(&seg, cut).unwrap();
    assert_eq!(recover(d.path()).unwrap().1[0].next_lsn, 3);
    for (field, v, both) in [(18, 1u8, false), (18, 3, false), (18, 3, true), (16, 9, false)] {
        let mut b = img.clone();
        set(&mut b, at, field, v);
        if both {
            set(&mut b, at + len, field, v);
        }
        fs::write(&seg, b).unwrap();
        let before = snapshot(d.path());
        assert!(matches!(Shard::open(d.path(), &leases()), Err(OpenError::Unsupported(_))), "byte {field}");
        assert!(before == snapshot(d.path()));
    }
}
