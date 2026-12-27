//! Duet probe for PR 743 (temporary; copied into rust/tests/ only while run). Makes a Rust space with 20
//! accounts, damages it in one way per case, then starts the real snc_rs_server on it and reports whether it
//! refused (exit code, last stderr line) or started (object count). Run:
//!   cargo test --release --test duet_probe_743 -- --nocapture --test-threads=1
use std::fs;
use std::io::Read;
use std::net::TcpListener;
use std::os::unix::fs::symlink;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use snc_core::account::*;
use snc_core::testdir::TestDir;
use snc_core::wal;
use snc_core::{Shard, init};

fn make(dir: &Path, n: u64, seg: u64) {
    init(dir).unwrap();
    let mut s = Shard::open_with(dir, seg).unwrap();
    for i in 0..n {
        let _ = s.create(TYPE_ID, &create_args(100 + i as i64, 1, b"a@b", b"n"));
        s.commit();
    }
}

fn segs(dir: &Path) -> Vec<std::path::PathBuf> {
    let mut v: Vec<_> = fs::read_dir(wal::stream_dir(dir)).unwrap().map(|e| e.unwrap().path()).collect();
    v.sort();
    v
}

/// "REFUSED rc=.. <msg>" or "STARTED objects N".
fn serve(dir: &Path) -> String {
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let mut c = Command::new(env!("CARGO_BIN_EXE_snc_rs_server"))
        .args(["--port", &port.to_string(), "--sb-placement", "unchecked", "--data-dir"])
        .arg(dir)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let t = Instant::now();
    loop {
        if let Some(st) = c.try_wait().unwrap() {
            let mut e = String::new();
            c.stderr.take().unwrap().read_to_string(&mut e).unwrap();
            return format!("REFUSED rc={:?} {}", st.code(), e.lines().last().unwrap_or("").trim());
        }
        if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() || t.elapsed() > Duration::from_secs(5) {
            break;
        }
        sleep(Duration::from_millis(20));
    }
    let _ = c.kill();
    let _ = c.wait();
    let mut e = String::new();
    c.stderr.take().unwrap().read_to_string(&mut e).unwrap();
    let line = e.lines().find(|l| l.contains("objects")).unwrap_or("?").to_string();
    format!("STARTED {}", line.trim())
}

fn case(name: &str, n: u64, seg: u64, f: impl FnOnce(&Path)) {
    let d = TestDir::new("duet743");
    make(d.path(), n, seg);
    f(d.path());
    println!("CASE {name:<55} => {}", serve(d.path()));
}

#[test]
fn probes() {
    let one = 64 << 20; // one segment
    let small = (wal::MAX_FLUSH + 2 * wal::BLOCK) as u64; // several segments
    case("baseline 20 objects", 20, one, |_| {});
    case("only segment renamed junk.wal", 20, one, |d| fs::rename(&segs(d)[0], wal::stream_dir(d).join("junk.wal")).unwrap());
    case("only segment renamed to valid name LSN 2", 20, one, |d| {
        fs::rename(&segs(d)[0], wal::stream_dir(d).join("0000000000000002.wal")).unwrap()
    });
    case("only segment renamed to valid name LSN 0", 20, one, |d| {
        fs::rename(&segs(d)[0], wal::stream_dir(d).join("0000000000000000.wal")).unwrap()
    });
    case("only segment moved to wal/s001", 20, one, |d| {
        fs::create_dir(d.join("wal/s001")).unwrap();
        fs::rename(&segs(d)[0], d.join("wal/s001/0000000000000001.wal")).unwrap()
    });
    case("only segment moved to top level", 20, one, |d| fs::rename(&segs(d)[0], d.join("0000000000000001.wal")).unwrap());
    case("only segment deleted (known INF)", 20, one, |d| fs::remove_file(&segs(d)[0]).unwrap());
    case("only segment truncated to 0 bytes", 20, one, |d| {
        fs::OpenOptions::new().write(true).open(&segs(d)[0]).unwrap().set_len(0).unwrap()
    });
    case("only segment truncated to 4096 (header only)", 20, one, |d| {
        fs::OpenOptions::new().write(true).open(&segs(d)[0]).unwrap().set_len(4096).unwrap()
    });
    case("only segment replaced by a directory", 20, one, |d| {
        let p = segs(d)[0].clone();
        fs::remove_file(&p).unwrap();
        fs::create_dir(&p).unwrap()
    });
    case("segment replaced by symlink to itself elsewhere", 20, one, |d| {
        let p = segs(d)[0].clone();
        let to = d.join("moved.bin");
        fs::rename(&p, &to).unwrap();
        symlink(&to, &p).unwrap()
    });
    case("wal/s000 deleted", 20, one, |d| fs::remove_dir_all(wal::stream_dir(d)).unwrap());
    case("wal/ deleted", 20, one, |d| fs::remove_dir_all(d.join("wal")).unwrap());
    case("wal/s000 renamed wal/s0", 20, one, |d| fs::rename(wal::stream_dir(d), d.join("wal/s0")).unwrap());
    case("extra empty file in wal/s000 named zzz", 20, one, |d| fs::write(wal::stream_dir(d).join("zzz"), b"").unwrap());
    case("extra empty newest segment 00..ff.wal (0 bytes)", 20, one, |d| {
        fs::write(wal::stream_dir(d).join("00000000000000ff.wal"), b"").unwrap()
    });
    case("extra zero-filled newest segment 00..ff.wal", 20, one, |d| {
        fs::write(wal::stream_dir(d).join("00000000000000ff.wal"), vec![0u8; 8192]).unwrap()
    });
    case("spare.tmp zero-filled", 20, one, |d| fs::write(wal::stream_dir(d).join("spare.tmp"), vec![0u8; 8192]).unwrap());
    case("spare.tmp with copy of real segment header only", 20, one, |d| {
        let h = fs::read(&segs(d)[0]).unwrap()[..4096].to_vec();
        fs::write(wal::stream_dir(d).join("spare.tmp"), h).unwrap()
    });
    case("spare.tmp as a directory", 20, one, |d| fs::create_dir(wal::stream_dir(d).join("spare.tmp")).unwrap());
    case("spare.tmp 0 bytes", 20, one, |d| fs::write(wal::stream_dir(d).join("spare.tmp"), b"").unwrap());
    for top in ["junk", "superblock.c", "ha-hold", "role.tmp", "history.tmp", "manifest", "lock", "lease_authority.tmp", "links_generation.lock", "cert.pem"] {
        case(&format!("extra top-level file {top}"), 20, one, |d| fs::write(d.join(top), b"x").unwrap());
    }
    case("empty dir ckpt", 20, one, |d| fs::create_dir(d.join("ckpt")).unwrap());
    case("dangling symlink role", 20, one, |d| symlink("/nonexistent", d.join("role")).unwrap());
    case("superblock.a deleted", 20, one, |d| fs::remove_file(d.join("superblock.a")).unwrap());
    case("both superblocks deleted", 20, one, |d| {
        fs::remove_file(d.join("superblock.a")).unwrap();
        fs::remove_file(d.join("superblock.b")).unwrap()
    });
    case("superblock.a truncated to 0", 20, one, |d| {
        fs::OpenOptions::new().write(true).open(d.join("superblock.a")).unwrap().set_len(0).unwrap()
    });
    case("multi-seg baseline", 1200, small, |d| println!("segments: {}", segs(d).len()));
    case("multi-seg: oldest segment deleted", 1200, small, |d| fs::remove_file(&segs(d)[0]).unwrap());
    case("multi-seg: newest segment deleted", 1200, small, |d| fs::remove_file(segs(d).last().unwrap()).unwrap());
    case("multi-seg: middle segment deleted", 1200, small, |d| {
        let s = segs(d);
        fs::remove_file(&s[s.len() / 2]).unwrap()
    });
    case("multi-seg: newest segment renamed junk.wal", 1200, small, |d| {
        fs::rename(segs(d).last().unwrap(), wal::stream_dir(d).join("junk.wal")).unwrap()
    });
    // A directory holding only a leftover "lock" file from a pre-743 Rust build whose init never finished.
    let d = TestDir::new("duet743-lockonly");
    fs::create_dir_all(d.path()).unwrap();
    fs::write(d.path().join("lock"), b"").unwrap();
    println!("CASE {:<55} => {}", "dir with only old lock file", serve(d.path()));
    let d = TestDir::new("duet743-empty");
    println!("CASE {:<55} => {}", "empty dir (fresh init)", serve(d.path()));
}
