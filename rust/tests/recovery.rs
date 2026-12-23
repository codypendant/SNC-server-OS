//! Recovery against damaged logs: torn last flushes (any subset of its blocks reached the disk)
//! must recover a prefix of the log and never refuse; damage anywhere else must refuse (C4).

mod common;

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use common::{Rng, crc32c, seed, set_watermark};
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
        set_watermark(d.path(), 0);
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
            set_watermark(d.path(), counts[k] as u64);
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

/// Offset of the last flush frame (type 6, 72 bytes) at or before `before`.
fn frame_before(b: &[u8], before: usize) -> usize {
    (0..=before & !7)
        .rev()
        .step_by(8)
        .find(|&at| b[at + 4..at + 8] == 72u32.to_le_bytes() && b[at + 16..at + 18] == 6u16.to_le_bytes())
        .unwrap()
}

/// Damage inside an earlier flush of the window is refused: a later flush's frames show its
/// records were acknowledged (AFR-D-02). Damage inside the newest flush leaves no later frame
/// (U-a), but the K2 watermark names it, so it refuses too; with the watermark below that flush
/// (it never completed) the same bytes are a torn tail.
#[test]
fn damage_inside_the_last_flush_window_reads_as_a_torn_tail() {
    let d = TestDir::new("window");
    let mut rng = Rng(seed());
    let snaps = run(d.path(), &mut rng, 20, 8 << 20);
    let img = snaps.last().unwrap().clone();
    let full = recover(d.path()).unwrap().1.next_lsn;
    let mut bad = img.clone();
    bad[BLOCK + 100] ^= 1;
    fs::write(last_segment(d.path()), &bad).unwrap();
    assert!(refuses(d.path()), "damage in the first of several flushes");
    let used = img.iter().rposition(|&b| b != 0).unwrap();
    let opening = frame_before(&img, frame_before(&img, used) - 8);
    let mut bad = img.clone();
    bad[opening + 72 + 9] ^= 1;
    fs::write(last_segment(d.path()), &bad).unwrap();
    assert!(refuses(d.path()), "damage in the newest acknowledged flush (U-a)");
    set_watermark(d.path(), u64::from_le_bytes(img[opening + 8..opening + 16].try_into().unwrap()) - 1);
    let (_, end, _) = recover(d.path()).unwrap();
    assert!(end.next_lsn < full);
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
    set_watermark(d.path(), 0);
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
    let first = recover(d.path()).unwrap().1.next_lsn + 5;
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
        Err(OpenError::Corrupt(m)) => assert!(m.contains("format 1, this build reads only 2"), "{m}"),
        r => panic!("{:?}", r.map(|_| ())),
    }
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
    init(d.path()).unwrap();
    let mut s = Shard::open_with(d.path(), 8 << 20).unwrap();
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
    assert!(refuses(d.path()), "acknowledged, by the watermark");
    set_watermark(d.path(), u64::from_le_bytes(img[newest + 8..newest + 16].try_into().unwrap()) - 1);
    assert!(recover(d.path()).is_ok());
}

fn refuses_with(dir: &Path, want: &str) {
    match recover(dir) {
        Err(OpenError::Corrupt(m)) => assert!(m.contains(want), "{m}"),
        r => panic!("not refused ({want}): {:?}", r.map(|_| ())),
    }
}

fn watermark(dir: &Path) -> PathBuf {
    wal::stream_dir(dir).join("watermark")
}

/// K2 gate 2, one copy: the watermark names the acknowledged end. U-b: a lost newest flush
/// refuses. FM-6: one sector of the newest watermark write landing on that flush refuses; a
/// flush's data written over the older watermark slot instead of its segment leaves the newer
/// slot naming it. FM-7: a lost newest segment, or a lost or damaged watermark file, refuses.
#[test]
fn the_watermark_refuses_a_lost_newest_flush_misdirected_writes_and_lost_files() {
    let d = TestDir::new("k2");
    let mut rng = Rng(seed());
    let img = run(d.path(), &mut rng, 20, 8 << 20).pop().unwrap();
    let seg = last_segment(d.path());
    let used = img.iter().rposition(|&b| b != 0).unwrap();
    let closing = frame_before(&img, used);
    let opening = frame_before(&img, closing - 8);
    let first = u64::from_le_bytes(img[opening + 8..opening + 16].try_into().unwrap());
    let mut lost = img.clone();
    lost[opening..closing + 72].fill(0);
    fs::write(&seg, &lost).unwrap();
    refuses_with(d.path(), &format!("acknowledged WAL records missing from LSN {first}"));

    let wm = fs::read(watermark(d.path())).unwrap();
    let generation = |s: &[u8]| u64::from_le_bytes(s[16..24].try_into().unwrap());
    let older = if generation(&wm[..BLOCK]) < generation(&wm[BLOCK..]) { 0 } else { BLOCK };
    let mut hit = wm.clone();
    hit[older..older + BLOCK].copy_from_slice(&img[opening / BLOCK * BLOCK..][..BLOCK]);
    fs::write(watermark(d.path()), &hit).unwrap();
    refuses_with(d.path(), &format!("acknowledged WAL records missing from LSN {first}"));
    fs::write(watermark(d.path()), &wm).unwrap();

    // The newest flush's watermark write lands on that flush's last record, one sector of it,
    // and the file stays at the flush before.
    let mut slot = img.clone();
    let at = (closing - 1) / 512 * 512;
    slot[at..at + 512].copy_from_slice(&wm[..512]);
    fs::write(&seg, &slot).unwrap();
    set_watermark(d.path(), first - 1);
    refuses_with(d.path(), "WAL watermark sector");
    fs::write(watermark(d.path()), &wm).unwrap();
    // Past the end it overwrote nothing acknowledged.
    let mut slot = img.clone();
    let at = (used + BLOCK) / BLOCK * BLOCK;
    slot[at..at + BLOCK].copy_from_slice(&wm[..BLOCK]);
    fs::write(&seg, &slot).unwrap();
    assert!(recover(d.path()).is_ok());
    fs::write(&seg, &img).unwrap();

    fs::remove_file(watermark(d.path())).unwrap();
    refuses_with(d.path(), "WAL watermark missing");
    fs::write(watermark(d.path()), vec![0u8; wm.len()]).unwrap();
    refuses_with(d.path(), "damaged WAL watermark");
    fs::write(watermark(d.path()), &wm).unwrap();

    let d2 = TestDir::new("k2seg");
    run(d2.path(), &mut rng, 300, (MAX_FLUSH + BLOCK) as u64);
    let segs = wal::segments(d2.path()).unwrap();
    assert!(segs.len() >= 3, "{} segments", segs.len());
    fs::remove_file(last_segment(d2.path())).unwrap();
    refuses_with(d2.path(), &format!("acknowledged WAL records missing from LSN {}", segs[segs.len() - 1]));
}

/// One watermark sector naming `lsn`, as the file's, or with one byte of the space (24) or of
/// the key (48) changed.
fn watermark_sector(wm: &[u8], lsn: u64, changed: Option<usize>) -> Vec<u8> {
    let mut s = wm[..512].to_vec();
    s[40..48].copy_from_slice(&lsn.to_le_bytes());
    if let Some(at) = changed {
        s[at] ^= 1;
    }
    s[12..16].fill(0);
    let crc = crc32c(&s);
    s[12..16].copy_from_slice(&crc.to_le_bytes());
    s
}

/// FM-6 searches from where the walk stops, under the watermark file's key: a sector inside a
/// valid record is payload; in a torn, never acknowledged flush whose first block alone reached
/// the disk, a sector under the file's key naming the end or later refuses, and one a client
/// could have written (any other key) or one of another space does not.
#[test]
fn watermark_images_in_payloads_and_torn_tails() {
    let d = TestDir::new("k2img");
    let mut rng = Rng(seed());
    let img = run(d.path(), &mut rng, 20, 8 << 20).pop().unwrap();
    let seg = last_segment(d.path());
    let wm = fs::read(watermark(d.path())).unwrap();
    let uuid: [u8; 16] = wm[24..40].try_into().unwrap();
    let next = wal::scan(d.path(), &uuid, |_| {}).unwrap().next_lsn;
    let at = (img.iter().rposition(|&b| b != 0).unwrap() + BLOCK) / BLOCK * BLOCK;
    let with = |sector: &[u8], torn: bool| {
        let mut payload = vec![7u8; 5000];
        payload[512 - wal::RECORD_HEADER..][..512].copy_from_slice(sector);
        let r = Record {
            lsn: next,
            rec_type: wal::RecType::Update,
            type_id: TYPE_ID,
            id: ObjectId::new(1, 1),
            version: 1,
            schema_ver: 1,
            payload: &payload,
        };
        let mut b = img.clone();
        let n = wal::encode(&r, &mut b[at..]);
        if torn {
            b[at + BLOCK..at + n].fill(0);
        }
        fs::write(&seg, &b).unwrap();
        wal::scan(d.path(), &uuid, |_| {}).map(|e| e.next_lsn)
    };
    assert_eq!(with(&watermark_sector(&wm, u64::MAX / 2, None), false).ok(), Some(next + 1));
    assert_eq!(with(&watermark_sector(&wm, next - 1, None), true).ok(), Some(next));
    assert_eq!(with(&watermark_sector(&wm, next, Some(48)), true).ok(), Some(next));
    assert_eq!(with(&watermark_sector(&wm, next, Some(24)), true).ok(), Some(next));
    match with(&watermark_sector(&wm, next, None), true) {
        Err(OpenError::Corrupt(m)) => assert!(m.contains("WAL watermark sector"), "{m}"),
        r => panic!("not refused: {:?}", r.map(|_| ())),
    }
}

/// The key is what client bytes cannot match: random per file, kept across reopens.
#[test]
fn each_watermark_file_has_its_own_random_key() {
    let key = |d: &Path| match recover(d).map(|r| r.2.uuid).ok().and_then(|u| wal::read_watermark(d, &u).ok()) {
        Some(wal::Watermark::At(_, _, k)) => k,
        _ => panic!("no watermark"),
    };
    let (a, b) = (TestDir::new("k2key-a"), TestDir::new("k2key-b"));
    for d in [&a, &b] {
        init(d.path()).unwrap();
        let mut s = Shard::open(d.path()).unwrap();
        let _ = s.create(TYPE_ID, &create_args(5, 1, b"a@b", b"n"));
        s.commit();
    }
    let (k, kb) = (key(a.path()), key(b.path()));
    assert!(k != [0u8; 16] && kb != [0u8; 16]);
    assert_ne!(k, kb);
    // A reopen that then commits rewrites the watermark: the key stays. If that first write after
    // the reopen is misdirected onto its own flush, the file still holds the key from before the
    // reopen, and refuses.
    let before = fs::read(watermark(a.path())).unwrap();
    let mut s = Shard::open(a.path()).unwrap();
    let _ = s.create(TYPE_ID, &create_args(6, 2, b"c@d", b"m"));
    s.commit();
    drop(s);
    assert_eq!(key(a.path()), k);
    let seg = last_segment(a.path());
    let mut img = fs::read(&seg).unwrap();
    let closing = frame_before(&img, img.iter().rposition(|&b| b != 0).unwrap());
    let now = fs::read(watermark(a.path())).unwrap();
    let generation = |s: &[u8]| u64::from_le_bytes(s[16..24].try_into().unwrap());
    let newest = if generation(&now[..BLOCK]) > generation(&now[BLOCK..]) { 0 } else { BLOCK };
    let at = (closing - 1) / 512 * 512;
    img[at..at + 512].copy_from_slice(&now[newest..newest + 512]);
    fs::write(&seg, &img).unwrap();
    fs::write(watermark(a.path()), &before).unwrap();
    refuses_with(a.path(), "WAL watermark sector");
}

/// A crash inside the watermark's creation, before the stream's first segment, is a crash alone:
/// the next open makes it again.
#[test]
fn a_watermark_cut_short_before_the_first_segment_is_made_again() {
    let d = TestDir::new("k2cut");
    init(d.path()).unwrap();
    fs::write(watermark(d.path()), [0u8; 100]).unwrap();
    let mut s = Shard::open(d.path()).unwrap();
    let _ = s.create(TYPE_ID, &create_args(5, 1, b"a@b", b"n"));
    s.commit();
    drop(s);
    assert_eq!(recover(d.path()).unwrap().1.next_lsn, 2);
}

/// Every acknowledgement finds the watermark on disk already naming it (design section 4, order
/// rule 3); Rust's writer is synchronous, so this is checked at each commit's return.
#[test]
fn each_acknowledged_end_is_on_the_watermark_before_the_ack() {
    let d = TestDir::new("k2ack");
    let mut rng = Rng(seed());
    init(d.path()).unwrap();
    let mut s = Shard::open_with(d.path(), (MAX_FLUSH + BLOCK) as u64).unwrap();
    let uuid = recover(d.path()).unwrap().2.uuid;
    let mut ids = Vec::new();
    for _ in 0..200 {
        let mut last = None;
        for _ in 0..1 + rng.below(60) {
            last = Some(if ids.is_empty() || rng.chance(10) {
                s.create(TYPE_ID, &create_args(1000, rng.next(), b"a@b", b"n"))
            } else {
                let id = ids[rng.below(ids.len() as u64) as usize];
                s.execute(id, OP_DEPOSIT, &amount_args(1, rng.next()), ExecOptions::default())
            });
        }
        s.commit();
        assert!(s.ready(last.unwrap()).is_ok());
        match wal::read_watermark(d.path(), &uuid).unwrap() {
            wal::Watermark::At(w, ..) => assert_eq!(w, s.durable_lsn()),
            _ => panic!("no watermark"),
        }
        ids = s.objects().map(|(id, _)| *id).collect();
    }
}
