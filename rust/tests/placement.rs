//! Superblock placement refusals (docs/AFR_D02_SB_PLACEMENT_DESIGN.md), with the result forced
//! by SNC_SB_PLACEMENT, which only `--features faults` builds read.
#![cfg(feature = "faults")]

use std::fs;
use std::path::Path;

use snc_core::testdir::{TestDir, leases};
use std::sync::{Barrier, OnceLock};
use std::thread;

use snc_core::{Config, OpenError, PLACEMENT_HOOK, Shard, init, init_with, recover};

static SENTINEL_DIR: OnceLock<String> = OnceLock::new();

fn names(dir: &Path) -> Vec<String> {
    let mut v: Vec<_> = fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    v.sort();
    v
}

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
        match forced("fail", || init(d.path(), &leases())) {
            Err(OpenError::Placement(m)) => assert!(m.contains("re-seeded or re-initialized"), "{m}"),
            other => panic!("{other:?}"),
        }
        assert!(names(d.path()).is_empty());
    }

    // A refused init removes only what it made: entries that appear while it runs stay, and the
    // retry then refuses the directory as not empty.
    let t = TestDir::new("place-foreign");
    fs::create_dir_all(t.path()).unwrap();
    *PLACEMENT_HOOK.lock().unwrap() = Some(|| {
        let d = Path::new(SENTINEL_DIR.get().unwrap());
        fs::write(d.join("foreign"), b"x").unwrap();
        fs::write(d.join("wal").join("s000").join("foreign"), b"x").unwrap();
    });
    SENTINEL_DIR.set(t.path().to_str().unwrap().to_string()).unwrap();
    assert!(matches!(forced("fail", || init(t.path(), &leases())), Err(OpenError::Placement(_))));
    *PLACEMENT_HOOK.lock().unwrap() = None;
    assert_eq!(names(t.path()), ["foreign", "wal"]);
    assert!(t.path().join("wal/s000/foreign").exists());
    assert!(matches!(init(t.path(), &leases()), Err(OpenError::AlreadyInitialized)));

    // Two initializers at once: whichever loses never removes the winner's space.
    for _ in 0..50 {
        let c = TestDir::new("place-race");
        let go = Barrier::new(2);
        let (won, lost) = forced("unchecked", || {
            thread::scope(|s| {
                let a = s.spawn(|| {
                    go.wait();
                    init_with(c.path(), &leases(), true)
                });
                go.wait();
                let b = init_with(c.path(), &leases(), false);
                (a.join().unwrap(), b)
            })
        });
        assert!(!matches!(lost, Ok(())), "{lost:?}");
        if won.is_ok() {
            recover(c.path()).unwrap();
        } else {
            assert!(matches!(won, Err(OpenError::InUse)), "{won:?}");
        }
    }

    // An existing space whose placement fails is refused before recovery writes: one copy of the
    // newest generation is missing, so rule 4 would rewrite it, yet both files stay as they were.
    let e = TestDir::new("place-open");
    init(e.path(), &leases()).unwrap();
    drop(Shard::open(e.path(), &leases()).unwrap());
    let g = recover(e.path()).unwrap().2.generation as usize;
    let b = e.path().join("superblock.b");
    let mut bytes = fs::read(&b).unwrap();
    bytes[(g % 2) * SPACING..(g % 2) * SPACING + 8192].fill(0);
    fs::write(&b, bytes).unwrap();
    let before = files(e.path());
    match forced("fail", || Shard::open(e.path(), &leases())) {
        Err(OpenError::Placement(m)) => assert!(m.contains("check failed"), "{m}"),
        other => panic!("{:?}", other.map(|_| ())),
    }
    assert_eq!(files(e.path()), before);

    // Placement that cannot be read: refused unless the operator accepts it.
    match forced("unchecked", || Shard::open(e.path(), &leases())) {
        Err(OpenError::Placement(m)) => assert!(m.contains("--sb-placement unchecked"), "{m}"),
        other => panic!("{:?}", other.map(|_| ())),
    }
    forced("unchecked", || {
        Shard::open_with(e.path(), &leases(), &Config { allow_unchecked: true, ..Config::default() })
    })
    .unwrap();
    let f = TestDir::new("place-unchecked");
    forced("unchecked", || init_with(f.path(), &leases(), true)).unwrap();
}
