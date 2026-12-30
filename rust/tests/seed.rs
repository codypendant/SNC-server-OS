//! A standby that starts without data gets the last checkpoint of its primary.

mod common;

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::thread::sleep;
use std::time::{Duration, Instant};

use common::cxx::cxx_bin;
use common::pair::*;
use snc_core::recover;
use snc_core::testdir::free_ports;

/// An account without what it has sent and taken in, where the numbers of these are, and how long one is.
const ACCOUNT: usize = 200;
const LISTED: std::ops::Range<usize> = 36..40;
const ENTRY: usize = 32;

struct Seeded {
    pair: Pair,
    port: String,
}

impl Seeded {
    fn new(tag: &str, bin: PathBuf) -> Seeded {
        Seeded { pair: Pair::new(tag, bin), port: free_ports(1).to_string() }
    }

    /// One that has written for a while, and taken checkpoints.
    fn primary(&self, every: &str) -> (Node, Client) {
        let p = self.pair.primary(&[&["--seed-port", &self.port, "--checkpoint-s", every][..], &ALONE].concat());
        let mut c = Client::new(&p);
        while !p.dir.join("ckpt").read_dir().is_ok_and(|mut d| d.any(|e| ckpt(&e.unwrap()) > 2)) {
            c.burst(200);
        }
        (p, c)
    }

    fn standby(&self, bin: &std::path::Path, flags: &[&str], env: &[(&str, String)]) -> Node {
        let from = format!("127.0.0.1:{}", self.port);
        self.pair.standby(bin, &[&["--seed-from", &from][..], flags].concat(), env)
    }
}

fn ckpt(e: &fs::DirEntry) -> u64 {
    e.file_name().to_str().and_then(|n| n.parse().ok()).unwrap_or(0)
}

/// Both hold the same. A primary lets go of settled transfers without a record, so a standby may still list them.
fn same(p: &std::path::Path, s: &std::path::Path) {
    let of = |dir| recover(dir).unwrap();
    let ((of_p, ends_p, _), (of_s, ends_s, _)) = (of(p), of(s));
    let (of_p, of_s): (BTreeMap<_, _>, BTreeMap<_, _>) = (of_p.into_iter().collect(), of_s.into_iter().collect());
    assert!(of_p.keys().eq(of_s.keys()));
    for (id, a) in &of_p {
        let b = &of_s[id];
        assert_eq!((a.version, a.type_id), (b.version, b.type_id), "{id:?}");
        let (mut a, mut b) = (a.payload.clone(), b.payload.clone());
        if a.len() >= ACCOUNT {
            let (some, all) = (a.split_off(ACCOUNT), b.split_off(ACCOUNT));
            assert!(some.chunks(ENTRY).all(|e| all.chunks(ENTRY).any(|l| l == e)), "{id:?} {some:?} {all:?}");
            a[LISTED].fill(0);
            b[LISTED].fill(0);
        }
        assert_eq!(a, b, "{id:?}");
    }
    let next = |all: Vec<snc_core::wal::ScanEnd>| all.iter().map(|e| e.next_lsn).collect::<Vec<_>>();
    assert_eq!(next(ends_p), next(ends_s));
}

/// Waits until both disks are equally far. (Checkpoints come and go too fast to read them.)
fn level(p: &Node, s: &Node) {
    let start = Instant::now();
    let mut before = Vec::new();
    while before.is_empty() || on_disk(p) != before || on_disk(s) != before || !p.status("live=2") {
        assert!(start.elapsed() < Duration::from_secs(30), "{before:?} {:?} {}", on_disk(s), s.log());
        before = on_disk(p);
        sleep(Duration::from_millis(50));
    }
}

fn settled_same(p: Node, s: Node) {
    level(&p, &s);
    let (dp, ds) = (p.dir.clone(), s.dir.clone());
    drop((p, s));
    same(&dp, &ds);
}

/// Under load, with the primary's log gone behind each of its checkpoints.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn each_engine_seeds_the_other() {
    let one = |tag: &str, primary: PathBuf, standby: PathBuf| {
        let all = Seeded::new(tag, primary);
        let (p, mut c) = all.primary("0.1");
        let mut s = all.standby(&standby, &["--checkpoint-s", "0.1"], &[]);
        let start = Instant::now();
        while !p.status("achievable=ha") {
            c.burst(100);
            assert!(!s.gone() && start.elapsed() < Duration::from_secs(20), "{} {}", p.log(), s.log());
        }
        c.burst(3000);
        assert!(s.log().contains("snc: seeded from 127.0.0.1:") && s.log().contains(" MiB\n"), "{}", s.log());
        assert!(p.log().contains("snc: seed of checkpoint ") && p.log().contains(" sent\n"), "{}", p.log());
        settled_same(p, s);
        // It has a space now, and asks for no other.
        let (p, mut c) = all.primary("0.1");
        let s = all.standby(&standby, &[], &[]).up();
        c.burst(500);
        assert_eq!(s.log().matches("snc: seeded from").count(), 1);
        settled_same(p, s);
    };
    std::thread::scope(|t| {
        t.spawn(|| one("seed-cr", cxx_bin(), rust_bin()));
        t.spawn(|| one("seed-rc", rust_bin(), cxx_bin()));
        t.spawn(|| one("seed-rr", rust_bin(), rust_bin()));
    });
}

/// Killed before any step of its seeding: it refuses what is there, or goes on, and is seeded again once that is gone.
#[cfg(feature = "faults")]
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn killed_at_any_step_it_is_seeded_again() {
    let one = |primary: PathBuf, first: usize| {
        let all = Seeded::new(&format!("seed-kill-{first}"), primary);
        let (p, mut c) = all.primary("0.1");
        let dir = all.pair.work.path().join("s");
        let (mut points, mut refused) = (std::collections::BTreeSet::new(), 0);
        for n in (first..90).step_by(4) {
            let _ = fs::remove_dir_all(&dir);
            let _ = fs::remove_file(dir.with_extension("log"));
            let fault = [("SNC_FAULT", format!("any:{n}:kill"))];
            let mut s = all.standby(&rust_bin(), &["--checkpoint-s", "0.05"], &fault);
            let start = Instant::now();
            while !s.gone() && start.elapsed() < Duration::from_secs(5) {
                c.burst(5);
            }
            assert!(s.gone(), "{n}: not killed");
            let log = s.log();
            let point = log.split("fault injected: ").nth(1).unwrap_or_else(|| panic!("{n}: {log}"));
            points.insert(point.split(' ').next().unwrap().to_string());
            drop(s);
            let mut s = all.standby(&rust_bin(), &[], &[]);
            while !s.gone() && !s.answers() {
                sleep(Duration::from_millis(10));
            }
            if s.gone() {
                let log = s.log();
                assert!(log.contains("has data but no superblock; clear it first"), "{n}: {point} {log}");
                refused += 1;
                fs::remove_dir_all(&dir).unwrap();
                s = all.standby(&rust_bin(), &[], &[]).up();
            }
            level(&p, &s);
            drop(s);
            println!("{n}: {point}");
            signal(&p, "-STOP"); // on a slow disk no copy is read before the next checkpoint takes it away
            same(&p.dir, &dir);
            signal(&p, "-CONT");
        }
        assert!(refused > 3, "{refused}");
        points
    };
    let points = std::thread::scope(|t| {
        let one = &one;
        let all: Vec<_> =
            (1..=4).map(|i| t.spawn(move || one(if i % 2 == 0 { cxx_bin() } else { rust_bin() }, i))).collect();
        all.into_iter().flat_map(|t| t.join().unwrap()).collect::<std::collections::BTreeSet<_>>()
    });
    for p in ["seed-create", "seed-write", "seed-sync", "sb-write", "header-write", "part-write"] {
        assert!(points.contains(p), "{p} not among {points:?}");
    }
}
