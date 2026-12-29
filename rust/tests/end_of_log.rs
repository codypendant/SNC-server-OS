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
    open();
    assert_eq!(history(&d), (second.clone(), vec![5]), "the hole is still in the log, and answered for");

    let file = d.path().join("history");
    fs::remove_file(&file).unwrap();
    open();
    let (third, forked) = history(&d);
    assert!(third != second);
    assert_eq!(forked, [5]);
    let whole = fs::read(&file).unwrap();
    for bad in [&whole[..whole.len() - 1], &whole[..3], &[]] {
        fs::write(&file, bad).unwrap();
        open();
        assert!(history(&d).0 != third);
    }
    let mut bad = whole.clone();
    bad[9] ^= 1;
    fs::write(&file, &bad).unwrap();
    open();
    let (fourth, forked) = history(&d);
    assert!(fourth != bad[8..24] && fourth != third);
    assert_eq!(forked, [5]);
    open();
    assert_eq!(history(&d), (fourth, vec![5]));

    // A stream that starts over at LSN 1 can drop those LSNs again.
    for f in fs::read_dir(wal::stream_dir(d.path(), 0)).unwrap() {
        fs::remove_file(f.unwrap().path()).unwrap();
    }
    fs::write(&file, &whole).unwrap();
    open();
    assert_eq!(history(&d), (third, vec![0]));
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
