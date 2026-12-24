//! Superblock placement refusals (docs/AFR_D02_SB_PLACEMENT_DESIGN.md), with the result forced
//! by SNC_SB_PLACEMENT, which only `--features faults` builds read.
#![cfg(feature = "faults")]

use std::fs;
use std::path::Path;

use snc_core::testdir::TestDir;
use snc_core::{DEFAULT_SEGMENT_BYTES, OpenError, Shard, init, init_with, recover};

const SPACING: usize = 8192 + (4 << 20);

fn forced<T>(value: &str, f: impl FnOnce() -> T) -> T {
    // SAFETY: this test binary has one test, so no other thread reads the environment.
    unsafe { std::env::set_var("SNC_SB_PLACEMENT", value) };
    let r = f();
    unsafe { std::env::remove_var("SNC_SB_PLACEMENT") };
    r
}

fn files(dir: &Path) -> Vec<Vec<u8>> {
    ["superblock.a", "superblock.b"].iter().map(|n| fs::read(dir.join(n)).unwrap()).collect()
}

#[test]
fn init_and_every_open_refuse_before_writing() {
    // A refused init writes no copy, and its retry refuses again.
    let d = TestDir::new("place-init");
    for _ in 0..2 {
        match forced("fail", || init(d.path())) {
            Err(OpenError::Placement(m)) => assert!(m.contains("re-seeded or re-initialized"), "{m}"),
            other => panic!("{other:?}"),
        }
        assert!(fs::read_dir(d.path()).unwrap().next().is_none(), "the directory is left empty");
    }

    // An existing space whose placement fails is refused before recovery writes: one copy of the
    // newest generation is missing, so rule 4 would rewrite it, yet both files stay as they were.
    let e = TestDir::new("place-open");
    init(e.path()).unwrap();
    drop(Shard::open(e.path()).unwrap());
    let g = recover(e.path()).unwrap().2.generation as usize;
    let b = e.path().join("superblock.b");
    let mut bytes = fs::read(&b).unwrap();
    bytes[(g % 2) * SPACING..(g % 2) * SPACING + 8192].fill(0);
    fs::write(&b, bytes).unwrap();
    let before = files(e.path());
    match forced("fail", || Shard::open(e.path())) {
        Err(OpenError::Placement(m)) => assert!(m.contains("check failed"), "{m}"),
        other => panic!("{:?}", other.map(|_| ())),
    }
    assert_eq!(files(e.path()), before);

    // Placement that cannot be read: refused unless the operator accepts it.
    match forced("unchecked", || Shard::open(e.path())) {
        Err(OpenError::Placement(m)) => assert!(m.contains("--sb-placement unchecked"), "{m}"),
        other => panic!("{:?}", other.map(|_| ())),
    }
    forced("unchecked", || Shard::open_checked(e.path(), DEFAULT_SEGMENT_BYTES, true)).unwrap();
    let f = TestDir::new("place-unchecked");
    forced("unchecked", || init_with(f.path(), true)).unwrap();
}
