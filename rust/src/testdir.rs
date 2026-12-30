use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::UNIX_EPOCH;

use crate::Config;
use crate::lease::{Block, FIRST_BLOCK_LEASE, Leases};

/// A scratch directory under the system temp dir, removed on drop.
pub struct TestDir(PathBuf);

impl TestDir {
    pub fn new(tag: &str) -> TestDir {
        static N: AtomicU64 = AtomicU64::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let p = std::env::temp_dir().join(format!("snc-rs-{tag}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        TestDir(p)
    }

    pub fn at(p: PathBuf) -> TestDir {
        let _ = std::fs::remove_dir_all(&p);
        TestDir(p)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

/// Everything below `dir`: each file's bytes, None for a directory.
pub fn snapshot(dir: &Path) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
    let mut all = BTreeMap::new();
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            all.extend(snapshot(&p));
            all.insert(p, None);
        } else {
            all.insert(p.clone(), Some(std::fs::read(p).unwrap()));
        }
    }
    all
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The first of `n` consecutive free ports. Below the ephemeral range, where a client's own port could take one before
/// the server binds it, and never the same one twice. Asked by connecting: a listener bound to try the port would live on
/// for a moment in a process another test is starting, and take that test's first connection.
pub fn free_ports(n: u16) -> u16 {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    const BLOCK: u16 = 16;
    const BLOCKS: u64 = 750;
    assert!(n <= BLOCK);
    let start = u64::from(std::process::id()) * 7919;
    (0..BLOCKS)
        .map(|_| 20_000 + BLOCK * ((start + NEXT.fetch_add(1, Ordering::Relaxed)) % BLOCKS) as u16)
        .find(|&p| (p..p + n).all(|p| TcpStream::connect(("127.0.0.1", p)).is_err()))
        .expect("no free ports")
}

pub const ID: u64 = 0x7e57_a07e;

/// A stand-in lease authority. Blocks follow the clock, so they also rise across the processes of one test.
pub fn leases() -> Leases {
    leases_of(ID)
}

pub fn leases_of(authority: u64) -> Leases {
    static NEXT: Mutex<u64> = Mutex::new(0);
    Leases::new(authority, move |want| {
        let now = FIRST_BLOCK_LEASE + UNIX_EPOCH.elapsed().unwrap().as_micros() as u64;
        let mut next = NEXT.lock().unwrap();
        let lo = now.max(*next);
        *next = lo + want;
        Some(Block { lo, hi: lo + want, authority })
    })
}

pub fn seg(segment_bytes: u64) -> Config {
    Config { segment_bytes, ..Config::default() }
}

/// `leases` behind the witness's line protocol, until this process ends: the server flags that name it.
pub fn lease_flags() -> [String; 4] {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let at = l.local_addr().unwrap().to_string();
    std::thread::spawn(move || {
        for mut s in l.incoming().map(Result::unwrap) {
            let mut line = String::new();
            let _ = BufReader::new(&s).read_line(&mut line);
            let want =
                line.trim().strip_prefix("LEASES TAKE ").and_then(|n| n.parse().ok()).expect("a LEASES TAKE line");
            let b = leases().ask(want).unwrap();
            let _ = writeln!(s, "BLOCK {} {} {:016x}", b.lo, b.hi, b.authority);
        }
    });
    ["--leases".into(), at, "--lease-authority".into(), format!("{ID:x}")]
}
