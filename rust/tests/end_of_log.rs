//! Where a log ends (docs/RUST_STAGE2_DESIGN.md section 2) and what an atomic group cut off there leaves: neither its
//! records nor its LSNs, and a new history (AFR-R-33).

mod common;

use std::fs;
use std::path::PathBuf;

use common::{Expect, FRAME, RECORD, Rng, account_records, images, log, seed};
use snc_core::testdir::{TestDir, leases, snapshot};
use snc_core::wal::{self, BLOCK};
use snc_core::{ObjectId, OpenError, Shard, init, recover};

/// A space with an empty log: its segment, and the first block of that.
fn space(tag: &str) -> (TestDir, PathBuf, Vec<u8>) {
    let d = TestDir::new(tag);
    init(d.path(), &leases()).unwrap();
    drop(Shard::open(d.path(), &leases()).unwrap());
    let seg = wal::stream_dir(d.path(), 0).join("0000000000000001.wal");
    let head = fs::read(&seg).unwrap()[..BLOCK].to_vec();
    (d, seg, head)
}

#[test]
fn a_torn_flush_is_read_and_a_damaged_log_refused() {
    let (d, seg, head) = space("images");
    for (name, image, expect) in images(&head, &mut Rng(seed())) {
        fs::write(&seg, image).unwrap();
        // Record n sets the version to n.
        let got = recover(d.path()).map(|(o, _, _)| o.get(&ObjectId::new(1, 1)).map_or(0, |o| o.version));
        match (expect, &got) {
            (Expect::AtLeast(n), Ok(v)) => assert!(*v >= n, "{name}: {v}"),
            (Expect::Exactly(n), Ok(v)) => assert_eq!(*v, n, "{name}"),
            (Expect::Refuse, Err(OpenError::Storage(m))) => assert!(m.contains("acknowledged WAL records"), "{m}"),
            _ => panic!("{name}: {got:?}, not {expect:?}"),
        }
    }
}

/// Records 1 and 2, a group of 40 over three blocks, and one more: cut at every step, the group counts only whole.
#[test]
fn a_group_cut_off_anywhere_is_dropped_whole() {
    let (d, seg, head) = space("cuts");
    let whole = log(&head, &[&account_records(1..44, false, |lsn| (3..42).contains(&lsn))]);
    let used = BLOCK + FRAME + 43 * RECORD;
    for cut in (BLOCK..used + 8).step_by(8) {
        let mut b = whole.clone();
        b.truncate(used + 2 * BLOCK);
        b[cut..].fill(0);
        fs::write(&seg, b).unwrap();
        // A record without its last bytes is whole if they are zero.
        let n = (1..=43)
            .take_while(|n| whole[cut..].iter().take((BLOCK + FRAME + n * RECORD).saturating_sub(cut)).all(|&b| b == 0))
            .count() as u64;
        let (objects, end, _) = recover(d.path()).unwrap();
        let live = objects.get(&ObjectId::new(1, 1)).map_or(0, |o| o.version);
        assert_eq!(live, if (3..42).contains(&n) { 2 } else { n }, "cut at {cut}");
        let hole = if (3..42).contains(&n) { n } else { 0 };
        assert_eq!((end[0].next_lsn, end[0].hole), (n + 1, hole), "cut at {cut}");
    }
}

/// No writer makes a group over two flushes, but it shows where rule C begins: at the physical end, not where the dropped
/// group began.
#[test]
fn a_group_over_two_flushes_ends_where_the_second_is_torn() {
    let (d, seg, head) = space("two-flushes");
    let records = account_records(1..101, false, |lsn| lsn < 100);
    let mut b = log(&head, &[&records[..2], &records[2..]]);
    b[3 * BLOCK..].fill(0);
    fs::write(&seg, b).unwrap();
    let whole = (BLOCK - FRAME) / RECORD;
    let end = &recover(d.path()).unwrap().1[0];
    assert_eq!((end.hole, end.next_lsn), (2 + whole as u64, 3 + whole as u64));
}

/// (ID, forked-through LSNs)
fn history(d: &TestDir) -> (Vec<u8>, Vec<u64>) {
    let b = fs::read(d.path().join("history")).unwrap();
    (b[8..24].to_vec(), b[32..b.len() - 4].as_chunks().0.iter().map(|l| u64::from_le_bytes(*l)).collect())
}

#[test]
fn a_dropped_group_takes_a_new_history_once() {
    let (d, seg, head) = space("history");
    let open = || drop(Shard::open(d.path(), &leases()).unwrap());
    let (first, forked) = history(&d);
    assert!(forked.is_empty());
    open();
    assert_eq!(history(&d), (first.clone(), vec![]), "a healthy start keeps it");

    fs::write(&seg, log(&head, &[&account_records(1..6, false, |lsn| lsn > 2)])).unwrap();
    open();
    let (second, forked) = history(&d);
    assert!(second != first);
    assert_eq!(forked, [5]);
    assert_eq!(recover(d.path()).unwrap().1[0].hole, 0, "a checkpoint covers the hole");
    open();
    assert_eq!(history(&d), (second.clone(), vec![5]));

    let file = d.path().join("history");
    let whole = fs::read(&file).unwrap();
    let mut flipped = whole.clone();
    flipped[9] ^= 1;
    for bad in [None, Some(&whole[..whole.len() - 1]), Some(&whole[..3]), Some(&[]), Some(&flipped)] {
        match bad {
            None => fs::remove_file(&file).unwrap(),
            Some(b) => fs::write(&file, b).unwrap(),
        }
        open();
        let (new, forked) = history(&d);
        assert!(new[..] != whole[8..24] && new[..] != flipped[8..24] && forked.is_empty());
        open();
        assert_eq!(history(&d), (new, vec![]));
    }
}

/// Killed after the new history and before the checkpoint: the hole is still in the log, and answered for.
#[test]
fn a_hole_still_in_the_log_is_answered_for_once() {
    let (d, seg, head) = space("hole");
    let ckpt = snapshot(&d.path().join("ckpt"));
    let sb = ["superblock.a", "superblock.b"].map(|n| (d.path().join(n), fs::read(d.path().join(n)).unwrap()));
    let torn = log(&head, &[&account_records(1..6, false, |lsn| lsn > 2)]);
    fs::write(&seg, &torn).unwrap();
    drop(Shard::open(d.path(), &leases()).unwrap());
    let first = history(&d);
    fs::remove_dir_all(d.path().join("ckpt")).unwrap();
    for (p, b) in &ckpt {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        if let Some(b) = b {
            fs::write(p, b).unwrap();
        }
    }
    sb.iter().for_each(|(p, b)| fs::write(p, b).unwrap());
    assert_eq!(recover(d.path()).unwrap().1[0].hole, 5);
    drop(Shard::open(d.path(), &leases()).unwrap());
    assert_eq!(history(&d), first);
}

/// A start that cannot read the file, or write the new one, has not changed anything a later start goes by.
#[test]
fn a_history_that_cannot_be_read_or_written_stops_the_start() {
    let (d, seg, head) = space("no-history");
    fs::write(&seg, log(&head, &[&account_records(1..6, false, |lsn| lsn > 2)])).unwrap();
    let before = snapshot(d.path());
    for name in ["history", "history.tmp"] {
        let path = d.path().join(name);
        let kept = fs::read(&path).ok();
        let _ = fs::remove_file(&path);
        fs::create_dir(&path).unwrap();
        let what = if name == "history" { "read failed:" } else { "cannot write" };
        match Shard::open(d.path(), &leases()) {
            Err(OpenError::Io(e)) => assert_eq!(wal::errno(&e), format!("{what} {} (errno 21)", path.display())),
            r => panic!("{:?}", r.map(|_| ())),
        }
        fs::remove_dir(&path).unwrap();
        if let Some(b) = kept {
            fs::write(&path, b).unwrap();
        }
        assert!(before == snapshot(d.path()), "{name}");
    }
}
