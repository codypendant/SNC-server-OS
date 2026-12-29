//! Lease blocks and the node files beside them (docs/AFR_LEASE_BLOCKS_FIRST_START.md, AFR-R-49, role): each refusal
//! leaves the directory as it was.

use std::fs::{self, File};
use std::time::Duration;

use snc_core::account::*;
use snc_core::lease::{Block, FIRST_BLOCK_LEASE, Leases};
use snc_core::testdir::{TestDir, leases, snapshot};
use snc_core::{Config, OpenError, Shard, init, wal};

fn fixed(lo: u64) -> Leases {
    Leases::new(7, move |want| Some(Block { lo, hi: lo + want, authority: 7 }))
}

/// A space with one account.
fn space(tag: &str, l: &Leases) -> TestDir {
    let d = TestDir::new(tag);
    init(d.path(), l).unwrap();
    add(&d, l);
    d
}

fn add(d: &TestDir, l: &Leases) -> snc_core::ObjectId {
    let mut s = Shard::open(d.path(), l).unwrap();
    let p = s.create(TYPE_ID, &create_args(5, 1, b"a@b", b"n"));
    s.wait(p).id
}

fn refused(d: &TestDir, l: &Leases, why: &str) {
    refused_with(d, l, &Config { io_fence_wait: Duration::from_millis(50), ..Config::default() }, why);
}

fn refused_with(d: &TestDir, l: &Leases, cfg: &Config, why: &str) {
    let before = snapshot(d.path());
    let e = Shard::open_with(d.path(), l, cfg).err().expect("opened");
    assert!(format!("{e:?}").contains(why), "{e:?}");
    assert!(snapshot(d.path()) == before, "a refused open changed the directory");
}

#[test]
fn only_a_directory_whose_role_is_primary_is_served() {
    let d = space("role", &leases());
    let role = d.path().join("role");
    assert_eq!(fs::read(&role).unwrap(), b"primary\n");
    for other in [&b"standby\n"[..], b"primary", b""] {
        fs::write(&role, other).unwrap();
        refused(&d, &leases(), "may hold a standby's records");
    }
    fs::remove_file(&role).unwrap();
    refused(&d, &leases(), "may hold a standby's records");
}

#[test]
fn a_standbys_directory_is_never_initialized() {
    let d = TestDir::new("role-init");
    fs::create_dir_all(d.path()).unwrap();
    fs::write(d.path().join("role"), b"standby\n").unwrap();
    assert!(matches!(init(d.path(), &leases()), Err(OpenError::AlreadyInitialized)));
    assert_eq!(fs::read_dir(d.path()).unwrap().count(), 1);
}

#[test]
fn a_wal_without_a_sound_io_fence_record_is_refused() {
    let d = space("fence", &leases());
    let fence = d.path().join("io_fence");
    let good = fs::read(&fence).unwrap();
    let mut bad = good.clone();
    bad[9] ^= 1;
    for b in [&bad[..], &good[..11], b""] {
        fs::write(&fence, b).unwrap();
        refused(&d, &leases(), "damaged ");
    }
    fs::remove_file(&fence).unwrap();
    refused(&d, &leases(), "without I/O fencing");
}

#[test]
fn a_start_waits_for_an_earlier_processs_io() {
    let d = space("fence-wait", &leases());
    let seg = wal::stream_dir(d.path(), 0).join(format!("{:016x}.wal", wal::segments(d.path(), 0).unwrap()[0]));
    let held = File::open(&seg).unwrap();
    held.lock().unwrap();
    let why = format!(
        "file still locked after 50 ms: {}; an earlier process's I/O has not finished (AFR-R-49)",
        seg.display()
    );
    refused(&d, &leases(), &why);
    let release = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        drop(held);
    });
    Shard::open(d.path(), &leases()).unwrap();
    release.join().unwrap();
}

#[test]
fn without_a_block_nothing_is_made_and_nothing_is_served() {
    let none = Leases::new(7, |_| None);
    let d = TestDir::new("noblock");
    assert!(matches!(init(d.path(), &none), Err(OpenError::Lease(_))));
    assert_eq!(fs::read_dir(d.path()).unwrap().count(), 0);
    let d = space("noblock-open", &fixed_rising());
    refused(&d, &none, "no mint lease block");
}

/// Init was cut off before its first superblock copy: what it left stays until a block is granted.
#[test]
fn without_a_block_an_interrupted_init_is_left_as_it_is() {
    let (d, none) = (TestDir::new("noblock-init"), Leases::new(7, |_| None));
    fs::create_dir_all(wal::stream_dir(d.path(), 0)).unwrap();
    for n in ["superblock.a", "superblock.b"] {
        fs::write(d.path().join(n), vec![0; 8192]).unwrap();
    }
    let before = snapshot(d.path());
    assert!(matches!(init(d.path(), &none), Err(OpenError::Lease(_))));
    let started = Shard::start(d.path(), &none, &Config::default(), 2, |_| {}, |_| Box::new(|| {}));
    assert!(matches!(started, Err(OpenError::Lease(_))));
    assert!(before == snapshot(d.path()));
    init(d.path(), &leases()).unwrap();
}

/// Where the operator allows it, a missing io_fence is written, but only by a start that is let in.
#[test]
fn a_missing_io_fence_is_written_only_once_the_start_is_let_in() {
    let d = TestDir::new("fence-late");
    init(d.path(), &fixed(FIRST_BLOCK_LEASE + 9)).unwrap();
    fs::remove_file(d.path().join("io_fence")).unwrap();
    let other = |want| Some(Block { lo: FIRST_BLOCK_LEASE + 10, hi: FIRST_BLOCK_LEASE + 10 + want, authority: 8 });
    refused(&d, &fixed(FIRST_BLOCK_LEASE + 10), "without I/O fencing");
    let adopt = || Config { io_fence_adopt: true, ..Config::default() };
    refused_with(&d, &Leases::new(8, other), &adopt(), "authority");
    refused_with(&d, &fixed(FIRST_BLOCK_LEASE), &adopt(), "below one this directory used");
    drop(Shard::open_with(d.path(), &fixed(FIRST_BLOCK_LEASE + 10), &adopt()).unwrap());
    assert!(d.path().join("io_fence").is_file());
}

#[test]
fn an_io_fence_through_a_link_is_refused_and_a_role_is_read() {
    let d = space("node-links", &leases());
    for n in ["io_fence", "role"] {
        let (p, away) = (d.path().join(n), d.path().join("away"));
        fs::rename(&p, &away).unwrap();
        std::os::unix::fs::symlink(&away, &p).unwrap();
        match n {
            "role" => drop(Shard::open(d.path(), &leases()).unwrap()), // as C++ does
            _ => refused(&d, &leases(), "not a regular file"),
        }
        fs::remove_file(&p).unwrap();
        fs::rename(&away, &p).unwrap();
    }
}

/// The loser must not remove or write what the winner is making.
#[test]
fn an_init_holds_the_directory_while_it_works() {
    let d = TestDir::new("two-inits");
    let path = d.path().to_owned();
    let l = Leases::new(7, move |want| {
        assert!(matches!(init(&path, &leases()), Err(OpenError::InUse)));
        Some(Block { lo: FIRST_BLOCK_LEASE, hi: FIRST_BLOCK_LEASE + want, authority: 7 })
    });
    init(d.path(), &l).unwrap();
}

fn fixed_rising() -> Leases {
    let next = std::sync::atomic::AtomicU64::new(FIRST_BLOCK_LEASE);
    Leases::new(7, move |want| {
        let lo = next.fetch_add(want, std::sync::atomic::Ordering::Relaxed);
        Some(Block { lo, hi: lo + want, authority: 7 })
    })
}

/// The superblock write that recorded a block is lost, and the authority went back to before it: only the log knows.
#[test]
fn a_block_holding_an_id_already_in_the_log_is_refused() {
    let d = TestDir::new("replayed");
    init(d.path(), &fixed(FIRST_BLOCK_LEASE)).unwrap();
    let names = ["superblock.a", "superblock.b"].map(|n| d.path().join(n));
    let old = names.clone().map(|p| fs::read(p).unwrap());
    let id = add(&d, &fixed(FIRST_BLOCK_LEASE + 5));
    names.iter().zip(&old).for_each(|(p, b)| fs::write(p, b).unwrap());
    refused(&d, &fixed(FIRST_BLOCK_LEASE + 5), "in the fresh lease block");
    assert_ne!(add(&d, &fixed(FIRST_BLOCK_LEASE + 6)), id);
}

/// A block counts as used from the open that took it, whether or not an ID came from it.
#[test]
fn a_block_below_the_last_one_taken_is_refused() {
    let d = TestDir::new("below");
    init(d.path(), &fixed(FIRST_BLOCK_LEASE)).unwrap();
    drop(Shard::open(d.path(), &fixed(FIRST_BLOCK_LEASE + 10)).unwrap());
    refused(&d, &fixed(FIRST_BLOCK_LEASE + 9), "below one this directory used");
    assert!(Shard::open(d.path(), &fixed(FIRST_BLOCK_LEASE + 11)).is_ok());
}
