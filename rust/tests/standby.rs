//! A Rust standby of a C++ primary (docs/RUST_STAGE4_DESIGN.md, slice A1). What a primary made of bytes can do to
//! either engine's standby is in tests/test_standby_link.py.

mod common;

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::sleep;
use std::time::{Duration, Instant};

use common::copy;
use common::cxx::cxx_bin;
use common::pair::*;
use snc_core::account::TYPE_ID;
use snc_core::recover;
use snc_core::testdir::snapshot;
use snc_core::wal::RecType;

/// Both engines in turn as the standby on one directory, each killed under writes.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn the_standby_holds_the_primarys_log_record_for_record() {
    let pair = Pair::new("sb-log", cxx_bin());
    let p = pair.primary(&ALONE);
    let mut c = Client::new(&p);
    c.burst(3000); // it reads these from the primary's disk
    for bin in [rust_bin(), cxx_bin(), rust_bin()] {
        let s = pair.standby(&bin, &[], &[]).up();
        for _ in 0..20 {
            c.burst(200);
        }
        let all = settled(&p, &s);
        c.burst(500);
        drop(s);
        c.burst(500);
        let seen: BTreeSet<_> = all.iter().flatten().map(|r| (r.1, r.2, r.5)).collect();
        for want in [
            (RecType::Create as u16, TYPE_ID, false),
            (RecType::Update as u16, TYPE_ID, false),
            (RecType::Update as u16, TYPE_ID, true),
            (RecType::Update as u16, 1, true),
            (RecType::Delete as u16, TYPE_ID, false),
        ] {
            assert!(seen.contains(&want), "{want:?} not in {seen:?}");
        }
        let (of_p, of_s) = (logs(&p.dir).unwrap(), logs(&pair.work.path().join("s")).unwrap());
        for (all, some) in of_p.iter().zip(of_s) {
            assert!(all.starts_with(&some));
        }
    }
    let s = pair.standby(&rust_bin(), &[], &[]).up();
    settled(&p, &s);
    let (dp, ds) = (p.dir.clone(), s.dir.clone());
    drop((p, s));
    assert_eq!(objects(&dp), objects(&ds));
}

/// What it checkpoints is what it holds in memory, an unused session too: only its primary ends one.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn its_checkpoints_hold_the_primarys_objects() {
    let pair = Pair::new("sb-ckpt", cxx_bin());
    let p = pair.primary(&NEVER_ALONE);
    let s = pair.standby(&rust_bin(), &["--checkpoint-s", "0.7", "--session-ttl-s", "1"], &[]).up();
    let mut c = Client::new(&p);
    let _unused = Client::new(&p);
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(4) {
        c.burst(300);
    }
    let last = settled_ends(&p, &s);
    let (dp, ds) = (p.dir.clone(), s.dir.clone());
    // One more, of a log that no longer changes.
    let taken = || recover(&ds).ok().map(|r| r.2.active_ckpt);
    let was = loop {
        if let Some(n) = taken() {
            break n;
        }
    };
    while taken().is_none_or(|n| n < was + 2) {
        assert!(start.elapsed() < Duration::from_secs(30));
        sleep(Duration::from_millis(50));
    }
    drop((p, s));
    assert!(was > 3, "{was}");
    assert_eq!(objects(&dp), objects(&ds));
    assert_eq!(ends(&ds), last);
}

/// Its disk stands still for longer than a lease, with 40 MiB on the way: the primary waits, the standby's memory does
/// not grow, nothing is acknowledged that it does not hold, and then they go on.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn a_disk_that_stands_still_holds_up_the_primary_and_fills_no_memory() {
    std::thread::scope(|t| {
        t.spawn(|| stands_still(&rust_bin()));
        t.spawn(|| stands_still(&cxx_bin()));
    });
}

fn stands_still(bin: &Path) {
    let pair = Pair::new(&format!("sb-stall-{}", bin.file_name().unwrap().display()), cxx_bin());
    {
        let p = pair.primary(&[]);
        let mut c = Client::new(&p);
        while fs::read_dir(p.dir.join("wal/s000")).unwrap().count() < 3 {
            c.burst(2000);
        }
    }
    let so = pair.work.path().join("stall.so");
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/stall_writes.c");
    assert!(Command::new("cc").args(["-shared", "-fPIC", "-o"]).arg(&so).arg(source).status().unwrap().success());
    let stall = pair.work.path().join("STALL");
    let env = [("LD_PRELOAD", so.display().to_string()), ("STALL", stall.display().to_string())];
    let s = pair.standby(bin, &["--wal-buffer-budget-bytes", "1048576"], &env).up();
    let base = s.rss_mib();
    fs::write(&stall, "").unwrap();
    let p = pair.primary(&NEVER_ALONE);
    let answered = AtomicBool::new(false);
    std::thread::scope(|t| {
        t.spawn(|| {
            Client::new(&p).burst(100);
            answered.store(true, Ordering::SeqCst);
        });
        let (start, used) = (Instant::now(), cpu(&s));
        while start.elapsed() < Duration::from_secs(3) {
            let now = s.rss_mib();
            // For each shard the budget and a receive buffer, and 4 MiB for all else that a first link needs.
            assert!(now < base + u64::from(SHARDS) * 9 + 4, "{}: {base} MiB, then {now}", bin.display());
            assert!(!answered.load(Ordering::SeqCst), "an OK for a write that the standby does not hold");
            sleep(Duration::from_millis(20));
        }
        // C++ looks for what its disk has done without a pause.
        assert!(bin == cxx_bin() || cpu(&s) - used < 100, "it spins while it waits");
        let links = s.log().matches("replication link from").count();
        assert_eq!(links, usize::from(SHARDS), "it waits on the link it has");
        fs::remove_file(&stall).unwrap();
    });
    settled(&p, &s);
}

/// The runbook's other way to a standby, and what a primary's directory forgets on that way.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn a_copy_of_the_primarys_directory_becomes_its_standby() {
    let pair = Pair::new("sb-copy", cxx_bin());
    let mut p = pair.primary(&ALONE);
    Client::new(&p).burst(1000);
    let at = |n: &str| pair.work.path().join(n);
    drop(p);
    copy(&at("p"), &at("s"));
    p = pair.primary(&ALONE);
    let s = pair.standby(&rust_bin(), &[], &[]).up();
    assert_eq!(fs::read(s.dir.join("role")).unwrap(), b"standby\n");
    Client::new(&p).burst(1000);
    settled(&p, &s);
    drop(s);
    // Not back to a primary by leaving out a flag.
    let before = snapshot(&at("s"));
    let mut s = Node::spawn(&rust_bin(), &at("s"), pair.ports[1], &pair.auth, &[], &[]);
    let start = Instant::now();
    while !s.gone() {
        assert!(start.elapsed() < Duration::from_secs(20));
        sleep(Duration::from_millis(10));
    }
    assert!(s.log().contains("this data directory was a standby's"), "{}", s.log());
    assert!(snapshot(&at("s")) == before);
}

/// In memory it would have no link and serve its clients.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn a_standby_needs_a_directory() {
    let pair = Pair::new("sb-none", cxx_bin());
    let start = |flags: &[&str]| {
        Command::new(rust_bin())
            .args(["--shards", "1", "--port", &pair.ports[1].to_string()])
            .args(["--admin-port", &(pair.ports[1] + 1).to_string()])
            .args(["--leases", &format!("127.0.0.1:{}", pair.auth.port), "--lease-authority", &pair.auth.id])
            .args(flags)
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    };
    // Whoever has its ports, it is refused before it wants them.
    let _taken = std::net::TcpListener::bind(("127.0.0.1", pair.ports[1])).unwrap();
    let link = pair.links.to_string();
    for none in [&["--standby", &link][..], &["--standby", &link, "--data-dir", ""]] {
        let out = start(none).wait_with_output().unwrap();
        let said = String::from_utf8(out.stderr).unwrap();
        assert_eq!((out.status.code(), said.contains("--standby needs --data-dir")), (Some(2), true), "{said}");
    }
    drop(_taken);
    let mut plain = Node { child: start(&[]), port: pair.ports[1] - 1, dir: pair.work.path().join("none") };
    fs::write(plain.dir.with_extension("log"), "").unwrap();
    plain = plain.up();
    assert!(plain.status("role=n") && plain.status("min_copies=0"));
}

/// Killed at each of the first `most` passes through `at`, on four pairs at once: it comes back and has everything. The
/// points it died at.
#[cfg(feature = "faults")]
fn killed_at(at: &str, most: usize) -> BTreeSet<String> {
    std::thread::scope(|t| {
        let all: Vec<_> = (1..=4).map(|first| t.spawn(move || killed_at_every_fourth(at, first, most))).collect();
        all.into_iter().flat_map(|t| t.join().unwrap()).collect()
    })
}

#[cfg(feature = "faults")]
fn killed_at_every_fourth(at: &str, first: usize, most: usize) -> BTreeSet<String> {
    let pair = Pair::new(&format!("sb-kill-{at}-{first}"), cxx_bin());
    let p = pair.primary(&ALONE);
    let mut c = Client::new(&p);
    c.burst(400);
    let dir = pair.work.path().join("s");
    let mut points = BTreeSet::new();
    for n in (first..=most).step_by(4) {
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_file(dir.with_extension("log"));
        let fault = [("SNC_FAULT", format!("{at}:{n}:kill"))];
        let mut s = pair.standby(&rust_bin(), &["--checkpoint-s", "0.05"], &fault);
        let start = Instant::now();
        while !s.gone() && start.elapsed() < Duration::from_secs(30) {
            c.burst(5);
        }
        assert!(s.gone(), "{n}: not killed");
        let log = s.log();
        let point = log.split("fault injected: ").nth(1).unwrap_or_else(|| panic!("{n}: {log}"));
        points.insert(point.split(' ').next().unwrap().to_string());
        drop(s);
        let s = pair.standby(&rust_bin(), &[], &[]).up();
        let end = settled_ends(&p, &s);
        drop(s);
        assert_eq!((objects(&p.dir), ends(&p.dir)), (objects(&dir), end), "{n}: {point}");
    }
    points
}

/// From its first start until it has taken a few checkpoints.
#[cfg(feature = "faults")]
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn killed_before_any_step_of_its_start_and_its_checkpoints_it_catches_up() {
    let points = killed_at("any", 120);
    for p in ["file-write", "file-rename", "header-write", "sb-write", "part-write", "ckpt-remove"] {
        assert!(points.contains(p), "{p} not among {points:?}");
    }
}

#[cfg(feature = "faults")]
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn killed_before_any_write_of_its_log_it_catches_up() {
    killed_at("wal-write", 40);
}
