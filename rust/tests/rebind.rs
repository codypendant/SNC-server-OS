//! `--rebind-authority OLD:NEW@F` (docs/AFR_AUTHORITY_REFOUND.md 4.2).

mod common;

use std::fs;
use std::io::{Read, Write};
use std::path::Path;
use std::process::Command;

use common::{crc32c, cxx};
use snc_core::account::{TYPE_ID, create_args};
#[cfg(feature = "faults")]
use snc_core::testdir::{ID, lease_flags};
use snc_core::testdir::{TestDir, free_ports, leases_of, snapshot};
use snc_core::{Config, ObjectId, OpenError, Rebind, Shard, Status, recover};

const OLD: u64 = 0xa1;
const NEW: u64 = 0xb2;
const OTHER: u64 = 0xc3;

const NONE: &str = "--rebind-authority: this directory records no lease authority to rebind";
const FOREIGN: &str = "--rebind-authority: this directory records another lease authority";
const ABOVE: &str = "--rebind-authority: this directory used leases above the refound floor: reseed it";
const NOT_ITS: &str = "the lease authority is not the one this directory took blocks from";

fn config(old: u64, new: u64, floor: u64) -> Config {
    Config { rebind: Some(Rebind { old, new, floor }), ..Config::default() }
}

fn start(d: &Path, authority: u64, cfg: &Config) -> Result<Vec<Shard>, OpenError> {
    Shard::start(d, &leases_of(authority), cfg, 2, |_| {}, |_| Box::new(|| {})).map(|(_, s)| s)
}

fn create(s: &mut Shard) -> ObjectId {
    let p = s.create(TYPE_ID, &create_args(0, 1, b"", b""));
    let r = s.wait(p);
    assert_eq!(r.status, Status::Ok);
    r.id
}

/// The refusal, which changed nothing.
fn refused(d: &Path, authority: u64, cfg: &Config, why: &str) {
    let before = snapshot(d);
    match start(d, authority, cfg) {
        Err(OpenError::Lease(m)) => assert_eq!(m, why),
        other => panic!("{why}: {:?}", other.map(|_| ())),
    }
    assert!(snapshot(d) == before, "{why}: the directory changed");
}

/// The directory's authority and the end of its newest block.
fn record(d: &Path) -> (u64, u64) {
    let sb = recover(d).unwrap().2;
    (sb.lease_authority, sb.lease_hi)
}

fn copies(d: &Path) -> [Vec<u8>; 2] {
    ["superblock.a", "superblock.b"].map(|n| fs::read(d.join(n)).unwrap())
}

fn put(d: &Path, copies: &[Vec<u8>; 2]) {
    fs::write(d.join("superblock.a"), &copies[0]).unwrap();
    fs::write(d.join("superblock.b"), &copies[1]).unwrap();
}

#[test]
fn a_directory_goes_over_to_the_new_authority_below_the_floor_only() {
    let dir = TestDir::new("rebind");
    let d = dir.path();
    let ids: Vec<_> = start(d, OLD, &Config::default()).unwrap().iter_mut().map(create).collect();
    let (_, used) = record(d);
    for _ in 0..2 {
        refused(d, NEW, &config(OLD, NEW, used - 1), ABOVE);
    }
    refused(d, NEW, &Config::default(), NOT_ITS);
    refused(d, NEW, &config(OTHER, NEW, used), FOREIGN);
    assert_eq!(record(d), (OLD, used));

    let old = copies(d);
    let mut shards = start(d, NEW, &config(OLD, NEW, used)).unwrap();
    assert!(shards[0].lease_block().0 >= used);
    let new = create(&mut shards[0]);
    assert!(new.lease() >= used && ids.iter().all(|&id| shards.iter().any(|s| s.objects().any(|o| *o.0 == id))));
    drop(shards);
    let (authority, now) = record(d);
    assert!(authority == NEW && now > used);

    // Done: the flag changes nothing more, though leases above the floor are used now.
    start(d, NEW, &config(OLD, NEW, used)).unwrap();
    start(d, NEW, &Config::default()).unwrap();
    refused(d, OLD, &Config::default(), NOT_ITS);
    refused(d, OLD, &config(NEW, OLD, used), ABOVE);

    // The superblock of before is back, and the log has an ID of the new block.
    put(d, &old);
    refused(d, NEW, &config(OLD, NEW, used), ABOVE);
    refused(d, NEW, &config(OLD, NEW, new.lease()), ABOVE);
    start(d, NEW, &config(OLD, NEW, new.lease() + 1)).unwrap();
}

#[test]
fn an_id_only_a_checkpoint_or_a_covered_segment_shows_counts() {
    let dir = TestDir::new("rebind-ckpt");
    let d = dir.path();
    let (mut c, mut shards) = {
        let notify = |_| Box::new(|| {}) as Box<dyn Fn() + Send>;
        Shard::start(d, &leases_of(OLD), &Config::default(), 2, |_| {}, notify).unwrap()
    };
    let kept = create(&mut shards[0]);
    let gone = create(&mut shards[0]);
    let p = shards[0].delete(gone, Default::default());
    assert_eq!(shards[0].wait(p).status, Status::Ok);
    c.take_from(&mut shards);
    drop((c, shards));
    let highest = |ids: &[ObjectId]| ids.iter().map(ObjectId::lease).max().unwrap();
    assert!(gone.lease() >= kept.lease());
    // As if both came from another node, whose blocks this superblock does not know.
    let mut sb = copies(d);
    for b in &mut sb {
        for slot in b.chunks_mut(8192).filter(|s| s.starts_with(b"SNC")) {
            slot[40..48].copy_from_slice(&(1u64 << 32).to_le_bytes());
            slot[64..80].copy_from_slice(&[(1u64 << 32).to_le_bytes(), ((1u64 << 32) + 1).to_le_bytes()].concat());
            slot[12..16].fill(0);
            let crc = crc32c(slot);
            slot[12..16].copy_from_slice(&crc.to_le_bytes());
        }
    }
    put(d, &sb);
    refused(d, NEW, &config(OLD, NEW, highest(&[kept, gone])), ABOVE);
    start(d, NEW, &config(OLD, NEW, highest(&[kept, gone]) + 1)).unwrap();
}

#[test]
fn a_new_directory_has_nothing_to_rebind() {
    let dir = TestDir::new("rebind-new");
    let d = dir.path();
    fs::create_dir(d).unwrap();
    match start(d, NEW, &config(OLD, NEW, 1 << 32)) {
        Err(OpenError::Lease(m)) => assert_eq!(m, NONE),
        other => panic!("{:?}", other.map(|_| ())),
    }
    assert!(!d.join("superblock.a").exists() && !d.join("wal").exists());
}

/// Killed before each write of the superblock, a rebind can be done again, and nobody ever goes on with the old one.
#[cfg(feature = "faults")]
#[test]
fn a_killed_rebind_is_finished_by_the_next() {
    for pass in 1.. {
        let dir = TestDir::new("rebind-kill");
        let d = dir.path();
        start(d, OLD, &Config::default()).unwrap().iter_mut().for_each(|s| assert!(!create(s).is_null()));
        let used = record(d).1;
        let mut c = Command::new(env!("CARGO_BIN_EXE_snc_rs_server"))
            .args(["--shards", "2", "--port", &free_ports(2).to_string(), "--data-dir"])
            .arg(d)
            .args(lease_flags())
            .args(["--rebind-authority", &format!("{OLD:x}:{ID:x}@{used}")])
            .env("SNC_FAULT", format!("sb-write:{pass}:kill"))
            .spawn()
            .unwrap();
        let end = std::time::Instant::now() + std::time::Duration::from_secs(2);
        let died = loop {
            match c.try_wait().unwrap() {
                Some(_) => break true,
                None if std::time::Instant::now() > end => break false,
                None => std::thread::sleep(std::time::Duration::from_millis(5)),
            }
        };
        let _ = c.kill();
        c.wait().unwrap();
        let bound = record(d).0;
        if !died {
            assert!(bound == ID && pass > 2, "{pass}");
            return;
        }
        assert!([OLD, ID].contains(&bound));
        match start(d, ID, &Config::default()) {
            Ok(_) => assert_eq!(bound, ID),
            Err(e) => assert!(bound == OLD && matches!(&e, OpenError::Lease(m) if m == NOT_ITS), "{e:?}"),
        }
        start(d, ID, &config(OLD, ID, used)).unwrap();
        assert_eq!(record(d).0, ID);
    }
}

/// Each engine rebinds the other's directory and goes on, and both refuse alike.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn both_engines_rebind_alike() {
    let w = TestDir::new("rebind-both");
    fs::create_dir_all(w.path()).unwrap();
    let bin = cxx::cxx_bin();
    let [old, new] = ["old", "new"].map(|n| cxx::Authority::start(&bin, &w.path().join(n)));
    let id = |a: &cxx::Authority| u64::from_str_radix(&a.id, 16).unwrap();
    let rust = Path::new(env!("CARGO_BIN_EXE_snc_rs_server"));
    // Runs until it serves, or gives the reason why not.
    let run = |bin: &Path, d: &Path, a: &cxx::Authority, rebind: Option<String>| -> Result<(), String> {
        let port = free_ports(2);
        let log = w.path().join("log");
        let mut c = Command::new(bin)
            .args(["--shards", "2", "--port", &port.to_string(), "--checkpoint-s", "0.05", "--data-dir"])
            .arg(d)
            .args(["--leases", &format!("127.0.0.1:{}", a.port), "--lease-authority", &a.id])
            .args(rebind.iter().flat_map(|r| ["--rebind-authority", r]))
            .stdout(fs::File::create(w.path().join("out")).unwrap())
            .stderr(fs::File::create(&log).unwrap())
            .spawn()
            .unwrap();
        while c.try_wait().unwrap().is_none() && std::net::TcpStream::connect(("127.0.0.1", port)).is_err() {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        // It listens before it has read the directory. Also time for a checkpoint.
        std::thread::sleep(std::time::Duration::from_millis(300));
        let gone = c.try_wait().unwrap().is_some();
        let _ = c.kill();
        c.wait().unwrap();
        let said = fs::read_to_string(&log).unwrap();
        if gone {
            return Err(said.lines().last().unwrap_or_default().into());
        }
        assert_eq!(said.contains("lease authority rebound to"), rebind.is_some(), "{said}");
        Ok(())
    };
    let take = || {
        let mut c = std::net::TcpStream::connect(("127.0.0.1", new.port)).unwrap();
        c.write_all(b"LEASES TAKE 65536\n").unwrap();
        let mut said = String::new();
        c.read_to_string(&mut said).unwrap();
        said.split(' ').nth(2).unwrap().parse::<u64>().unwrap()
    };
    for (founder, next) in [(&*bin, rust), (rust, &*bin)] {
        let d = w.path().join(if founder == rust { "r" } else { "c" });
        run(founder, &d, &old, None).unwrap();
        let used = record(&d).1;
        while take() < used {}
        let rebind = |floor: u64| Some(format!("{}:{}@{floor}", old.id, new.id));
        for engine in [&*bin, rust] {
            for (arg, why) in
                [(rebind(used - 1), ABOVE), (Some(format!("{OTHER:x}:{}@{used}", new.id)), FOREIGN), (None, NOT_ITS)]
            {
                let no = run(engine, &d, &new, arg).unwrap_err();
                assert!(no.contains(why), "{}: {no}", engine.display());
            }
        }
        run(next, &d, &new, rebind(used)).unwrap();
        assert_eq!(record(&d).0, id(&new));
        run(founder, &d, &new, None).unwrap();
        assert!(run(founder, &d, &old, None).unwrap_err().contains(NOT_ITS));
    }
}
