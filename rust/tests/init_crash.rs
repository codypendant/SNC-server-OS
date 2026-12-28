//! A crash during init (crash design rule 3, docs/AFR_001_D02_CRASH_DESIGN.md): no valid superblock copy
//! and nothing else init makes means init never finished and runs again; anything more is refused.
#![cfg(feature = "faults")]

use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use snc_core::testdir::{TestDir, lease_flags, leases};
use snc_core::{OpenError, Shard, init, recover};

/// snc_rs_server's init, aborted at the given pass through the superblock copy write.
fn killed_at_copy(dir: &Path, pass: u32) {
    let out = server(dir).env("SNC_FAULT", format!("sb-write:{pass}:kill")).output().unwrap();
    let log = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success() && log.contains(&format!("fault injected: sb-write pass {pass}")), "{log}");
}

fn server(dir: &Path) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_snc_rs_server"));
    c.args(["--shards", "1", "--port", "0", "--data-dir"]).arg(dir).args(lease_flags());
    c
}

/// snc_rs_server must refuse to start on `dir`.
fn server_refuses(dir: &Path) {
    let mut c = server(dir).spawn().unwrap();
    let end = Instant::now() + Duration::from_secs(10);
    while c.try_wait().unwrap().is_none() {
        if Instant::now() > end {
            c.kill().unwrap();
            panic!("snc_rs_server started on {dir:?}");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!c.wait().unwrap().success());
}

fn refused(dir: &Path) {
    assert!(matches!(init(dir, &leases()), Err(OpenError::AlreadyInitialized)));
    match recover(dir).err() {
        Some(OpenError::Corrupt(m)) => assert!(m.starts_with("no valid SNC superblock in "), "{m}"),
        other => panic!("{other:?}"),
    }
}

/// One test: a child spawned beside a test that reopens a released shard can hold its lock (InUse).
#[test]
fn a_kill_before_the_first_copy_leaves_init_to_run_again() {
    let d = TestDir::new("initkill");
    killed_at_copy(d.path(), 1);
    assert!(matches!(recover(d.path()).err(), Some(OpenError::NotInitialized)));
    init(d.path(), &leases()).unwrap();
    let mut s = Shard::open(d.path(), &leases()).unwrap();
    let p = s.create(snc_core::account::TYPE_ID, &snc_core::account::create_args(5, 1, b"a@b", b"n"));
    assert_eq!(s.wait(p).status, snc_core::Status::Ok);
    drop(s);
    assert!(matches!(init(d.path(), &leases()), Err(OpenError::AlreadyInitialized)));

    // Files cut short or missing as a crash inside create_files leaves them: still unfinished.
    let d = TestDir::new("initkill-files");
    killed_at_copy(d.path(), 1);
    fs::remove_file(d.path().join("superblock.b")).unwrap();
    fs::OpenOptions::new().write(true).open(d.path().join("superblock.a")).unwrap().set_len(100).unwrap();
    init(d.path(), &leases()).unwrap();
    drop(Shard::open(d.path(), &leases()).unwrap());

    // Init's wal tree without superblock files (a crash before create_files, or inside its undo): init runs.
    let d = TestDir::new("initkill-walonly");
    killed_at_copy(d.path(), 1);
    fs::remove_file(d.path().join("superblock.a")).unwrap();
    fs::remove_file(d.path().join("superblock.b")).unwrap();
    fs::remove_dir(d.path().join("wal/s000")).unwrap();
    init(d.path(), &leases()).unwrap();
    drop(Shard::open(d.path(), &leases()).unwrap());

    // A superblock file init did not make (no wal/s000 beside it) is refused and kept, by init and the server.
    let d = TestDir::new("initkill-theirs");
    fs::create_dir_all(d.path()).unwrap();
    fs::write(d.path().join("superblock.b"), b"theirs").unwrap();
    assert!(matches!(init(d.path(), &leases()), Err(OpenError::AlreadyInitialized)));
    assert!(recover(d.path()).is_err());
    server_refuses(d.path());
    assert_eq!(fs::read(d.path().join("superblock.b")).unwrap(), b"theirs");
    assert!(!d.path().join("superblock.a").exists() && !d.path().join("wal").exists());

    // Anything more is refused and kept.
    for extra in ["wal/s000/0000000000000001.wal", "wal/s000/spare.tmp", "wal/s001", "ckpt", "superblock.c"] {
        let d = TestDir::new("initkill-extra");
        killed_at_copy(d.path(), 1);
        let p = d.path().join(extra);
        if extra.contains('.') {
            fs::write(&p, b"x").unwrap()
        } else {
            fs::create_dir(&p).unwrap()
        }
        refused(d.path());
        assert!(p.exists(), "{extra}");
    }

    // One valid copy (killed at the second write): a space, never re-initialized; open restores the copy.
    let d = TestDir::new("initkill-copy");
    killed_at_copy(d.path(), 2);
    let a = fs::read(d.path().join("superblock.a")).unwrap();
    assert!(matches!(init(d.path(), &leases()), Err(OpenError::AlreadyInitialized)));
    assert_eq!(fs::read(d.path().join("superblock.a")).unwrap(), a);
    drop(Shard::open(d.path(), &leases()).unwrap());
}
