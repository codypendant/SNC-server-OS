//! A Rust standby of a C++ primary (docs/RUST_STAGE4_DESIGN.md, slice A1). What a primary made of bytes can do to
//! either engine's standby is in tests/test_standby_link.py.

mod common;

use std::collections::BTreeSet;
use std::fs;
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::sleep;
use std::time::{Duration, Instant};

use common::cxx::{Authority, cxx_bin};
use common::wire::{ask, frame, read_resp};
use common::{Rng, copy, seed};
use snc_core::account::*;
use snc_core::testdir::{TestDir, free_ports, snapshot};
use snc_core::wal::RecType;
use snc_core::{ObjectId, Status, owner, recover, wal};

const SHARDS: u16 = 2;
/// It goes on alone after 300 ms.
const ALONE: [&str; 3] = ["--replica-timeout-ms", "300", "--accept-acked-write-loss"];
const NEVER_ALONE: [&str; 2] = ["--replica-timeout-ms", "0"];

fn rust_bin() -> PathBuf {
    env!("CARGO_BIN_EXE_snc_rs_server").into()
}

struct Node {
    child: Child,
    port: u16,
    dir: PathBuf,
}

impl Node {
    fn spawn(bin: &Path, dir: &Path, port: u16, auth: &Authority, flags: &[&str], env: &[(&str, String)]) -> Node {
        let child = Command::new(bin)
            .args(["--shards", &SHARDS.to_string(), "--port", &port.to_string()])
            .args(["--admin-port", &(port + SHARDS).to_string(), "--data-dir"])
            .arg(dir)
            .args(["--leases", &format!("127.0.0.1:{}", auth.port), "--lease-authority", &auth.id])
            .args(flags)
            .envs(env.iter().map(|(k, v)| (k, v)))
            .stdout(Stdio::null())
            .stderr(fs::OpenOptions::new().create(true).append(true).open(dir.with_extension("log")).unwrap())
            .spawn()
            .unwrap();
        Node { child, port, dir: dir.into() }
    }

    fn up(mut self) -> Node {
        for _ in 0..800 {
            if TcpStream::connect(("127.0.0.1", self.port + SHARDS)).is_ok() {
                return self;
            }
            assert!(!self.gone(), "{}", self.log());
            sleep(Duration::from_millis(25));
        }
        panic!("not up: {}", self.log());
    }

    fn gone(&mut self) -> bool {
        self.child.try_wait().unwrap().is_some()
    }

    fn log(&self) -> String {
        fs::read_to_string(self.dir.with_extension("log")).unwrap()
    }

    fn status(&self, want: &str) -> bool {
        ask(self.port + SHARDS, "STATUS").split_whitespace().any(|w| w == want)
    }

    fn rss_mib(&self) -> u64 {
        let s = fs::read_to_string(format!("/proc/{}/status", self.child.id())).unwrap();
        let kib = s.lines().find_map(|l| l.strip_prefix("VmRSS:")).unwrap().trim().trim_end_matches(" kB");
        kib.parse::<u64>().unwrap() >> 10
    }
}

/// What its threads have used, in hundredths of a second.
fn cpu(n: &Node) -> u64 {
    let stat = fs::read_to_string(format!("/proc/{}/stat", n.child.id())).unwrap();
    let f: Vec<&str> = stat.rsplit(')').next().unwrap().split_whitespace().collect();
    f[11].parse::<u64>().unwrap() + f[12].parse::<u64>().unwrap()
}

impl Drop for Node {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// A primary's port and its standby's, with the standby's links above them.
struct Pair {
    work: TestDir,
    auth: Authority,
    ports: [u16; 2],
    links: u16,
}

impl Pair {
    fn new(tag: &str) -> Pair {
        let work = TestDir::new(tag);
        fs::create_dir_all(work.path()).unwrap();
        let auth = Authority::start(&cxx_bin(), &work.path().join("witness"));
        Pair { work, auth, ports: [free_ports(SHARDS + 1), free_ports(SHARDS + 1)], links: free_ports(SHARDS) }
    }

    fn primary(&self, flags: &[&str]) -> Node {
        let to = format!("127.0.0.1:{}", self.links);
        let mut all = if flags.is_empty() { vec![] } else { vec!["--replica-of", &to] };
        all.extend(flags);
        Node::spawn(&cxx_bin(), &self.work.path().join("p"), self.ports[0], &self.auth, &all, &[]).up()
    }

    fn standby(&self, bin: &Path, flags: &[&str], env: &[(&str, String)]) -> Node {
        let uuid = recover(&self.work.path().join("p")).unwrap().2.uuid;
        let (links, uuid) = (self.links.to_string(), uuid.iter().map(|b| format!("{b:02x}")).collect::<String>());
        let all = [&["--standby", &links, "--space-uuid", &uuid][..], flags].concat();
        Node::spawn(bin, &self.work.path().join("s"), self.ports[1], &self.auth, &all, env)
    }
}

/// A client with a session on each shard and what it created.
struct Client {
    conns: Vec<TcpStream>,
    rng: Rng,
    ids: Vec<ObjectId>,
    sessions: Vec<(ObjectId, u64)>,
}

impl Client {
    fn new(p: &Node) -> Client {
        let to = |s| TcpStream::connect(("127.0.0.1", p.port + s)).unwrap();
        let conns: Vec<_> = (0..SHARDS).map(to).collect();
        conns.iter().for_each(|c| c.set_read_timeout(Some(Duration::from_secs(30))).unwrap());
        let mut c = Client { conns, rng: Rng(seed()), ids: Vec::new(), sessions: Vec::new() };
        c.sessions = (0..SHARDS).map(|s| (c.one(s, frame(7, 0, 0, 0, ObjectId::NULL, 0, &[])), 0)).collect();
        c
    }

    fn one(&mut self, shard: u16, f: Vec<u8>) -> ObjectId {
        std::io::Write::write_all(&mut self.conns[usize::from(shard)], &f).unwrap();
        let r = read_resp(&mut self.conns[usize::from(shard)]);
        assert_eq!(r.status, Status::Ok as u16, "{r:?}");
        r.id
    }

    /// Requests sent together, of every kind that writes; a delete of an account with money in it is refused.
    fn burst(&mut self, requests: usize) {
        let mut sent = Vec::new();
        for i in 0..requests {
            let any = |c: &mut Client| c.ids[c.rng.below(c.ids.len() as u64) as usize];
            let at = self.rng.below(SHARDS.into()) as usize;
            let kind = if self.ids.len() < 20 { 0 } else { self.rng.below(12) };
            let (mut kind_flags, mut op, mut to, mut args) = ((1, 0), OP_DEPOSIT, ObjectId::NULL, Vec::new());
            match kind {
                0 => (kind_flags.0, op, args) = (2, TYPE_ID, create_args(self.rng.below(2) as i64, 1, b"a@b", b"n")),
                1 => (kind_flags.0, op, to) = (3, 0, any(self)),
                2..=5 => {
                    (op, to) = (OP_TRANSFER, any(self));
                    let other = any(self);
                    args = [&other.to_bytes()[..], &amount_args(1, 1)].concat();
                }
                6 => (op, to, args) = (OP_WITHDRAW, any(self), amount_args(1, 1).to_vec()),
                _ => (to, args) = (any(self), amount_args(1 + self.rng.below(9) as i64, 1).to_vec()),
            }
            if kind > 1 && self.rng.chance(50) {
                let (session, last) = &mut self.sessions[usize::from(owner(to, SHARDS))];
                *last += 1;
                kind_flags.1 = 4;
                args = [&session.to_bytes()[..], &last.to_le_bytes(), &args].concat();
            }
            let f = frame(kind_flags.0, kind_flags.1, op, i as u64, to, 0, &args);
            std::io::Write::write_all(&mut self.conns[at], &f).unwrap();
            sent.push((at, kind == 0));
        }
        for (at, creates) in sent {
            let r = read_resp(&mut self.conns[at]);
            if creates && r.status == Status::Ok as u16 {
                self.ids.push(r.id);
            }
        }
    }
}

type Logged = (u64, u16, u32, ObjectId, u64, bool, Vec<u8>);

/// Each stream's records from its first segment on.
fn logs(dir: &Path) -> Option<Vec<Vec<Logged>>> {
    let uuid = snc_core::recover(dir).ok()?.2.uuid;
    (0..SHARDS)
        .map(|s| {
            let mut all = Vec::new();
            wal::scan(dir, s, &uuid, *wal::segments(dir, s).ok()?.first()?, |r| {
                let kind = r.rec_type as u16;
                all.push((r.lsn, kind, r.type_id, r.id, r.version, r.group_next, r.payload.to_vec()));
            })
            .ok()?;
            Some(all)
        })
        .collect()
}

/// How far each shard's disk is.
fn on_disk(n: &Node) -> Vec<String> {
    let all = ask(n.port + SHARDS, "GAUGES");
    all.split_whitespace().filter(|g| g.contains("wal_durable_lsn=")).map(str::to_owned).collect()
}

/// Waits until the standby holds the primary's log to its end, and says what both hold.
fn settled(p: &Node, s: &Node) -> Vec<Vec<Logged>> {
    let start = Instant::now();
    let mut before = Vec::new();
    loop {
        let (of_p, of_s) = (on_disk(p), on_disk(s));
        assert_eq!(of_p.len(), usize::from(SHARDS));
        // Reading the logs takes long.
        let same = of_p == of_s && of_p == before && p.status("live=2") && s.status("live=2");
        if same
            && let (Some(all), Some(of_s)) = (logs(&p.dir), logs(&s.dir))
            && all == of_s
        {
            return all;
        }
        assert!(start.elapsed() < Duration::from_secs(60), "{of_p:?} {of_s:?}: {} {}", p.log(), s.log());
        before = of_p;
        sleep(Duration::from_millis(50));
    }
}

/// The objects a start would serve.
fn objects(dir: &Path) -> Vec<(ObjectId, u64, Vec<u8>)> {
    let mut all: Vec<_> = recover(dir).unwrap().0.into_iter().map(|(id, o)| (id, o.version, o.payload)).collect();
    all.sort();
    all
}

/// Both engines in turn as the standby on one directory, each killed under writes.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn the_standby_holds_the_primarys_log_record_for_record() {
    let pair = Pair::new("sb-log");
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
    let pair = Pair::new("sb-ckpt");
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

fn ends(dir: &Path) -> Vec<u64> {
    recover(dir).unwrap().1.iter().map(|e| e.next_lsn).collect()
}

fn settled_ends(p: &Node, s: &Node) -> Vec<u64> {
    let start = Instant::now();
    let mut before = Vec::new();
    loop {
        let of = |n: &Node| recover(&n.dir).map(|r| r.1.iter().map(|e| e.next_lsn).collect::<Vec<_>>()).ok();
        let (of_p, of_s) = (of(p), of(s));
        if of_p.is_some() && of_p == of_s && of_p.as_ref() == Some(&before) {
            return before;
        }
        assert!(start.elapsed() < Duration::from_secs(60), "never the same: {of_p:?} {of_s:?} {}", s.log());
        before = of_p.unwrap_or_default();
        sleep(Duration::from_millis(50));
    }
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
    let pair = Pair::new(&format!("sb-stall-{}", bin.file_name().unwrap().display()));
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
            assert!(now < base + u64::from(SHARDS) * 9, "{base} MiB, then {now}");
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
    let pair = Pair::new("sb-copy");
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
    let pair = Pair::new("sb-none");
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
    let pair = Pair::new(&format!("sb-kill-{at}-{first}"));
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
        while !s.gone() && start.elapsed() < Duration::from_secs(5) {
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
