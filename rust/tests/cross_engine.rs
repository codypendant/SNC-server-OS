//! Both engines claim the same format 3: each reads the other's superblock and WAL to the
//! same records, and each refuses the other's log with a lost middle flush.
//!
//! Needs the C++ helper (tests/xengine.cpp): SNC_CXX_XENGINE=/path/to/xengine cargo test -- --ignored

mod common;

use std::fs::{self, OpenOptions};
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, PoisonError};

use common::crc32c;
use snc_core::account::*;
use snc_core::testdir::TestDir;
use snc_core::wal::{self, BLOCK};
use snc_core::{ExecOptions, Shard, init, init_with, recover};

/// A child's copies of our descriptors, shard locks included, are released only when it returns from
/// exec, after spawn has returned to us (deferred fput), so a lock taken again could meet one (InUse).
/// Children run to exit under FORK, and such locks are taken under it.
static FORK: Mutex<()> = Mutex::new(());

fn unforked<T>(f: impl FnOnce() -> T) -> T {
    let _g = FORK.lock().unwrap_or_else(PoisonError::into_inner);
    f()
}

fn xengine(mode: &str, dir: &Path) -> (bool, String) {
    let bin = std::env::var("SNC_CXX_XENGINE").expect("set SNC_CXX_XENGINE to the built xengine");
    let out = unforked(|| Command::new(bin).arg(mode).arg(dir).output()).unwrap();
    let ok = out.status.success();
    (ok, if ok { String::from_utf8(out.stdout).unwrap() } else { String::from_utf8(out.stderr).unwrap() })
}

const LOST: &str = "acknowledged WAL records missing";

fn refused_by_both(dir: &Path) {
    let e = recover(dir).err().expect("Rust recovered a log with a lost middle flush");
    assert!(format!("{e:?}").contains(LOST), "{e:?}");
    let (ok, err) = xengine("read", dir);
    assert!(!ok && err.contains(LOST), "C++: {err}");
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// The superblock and records as Rust reads them, in xengine's `read` format.
fn rust_view(dir: &Path) -> String {
    let (_, _, sb) = recover(dir).unwrap();
    let mut s = format!("sb {} {} {} {}\n", sb.generation, sb.next_lease, sb.active_ckpt, hex(&sb.uuid));
    wal::scan(dir, &sb.uuid, |r| {
        let id = r.id.to_bytes();
        let (hi, lo) =
            (u64::from_le_bytes(id[..8].try_into().unwrap()), u64::from_le_bytes(id[8..].try_into().unwrap()));
        s += &format!(
            "rec {} {} {} {hi} {lo} {} {} {}\n",
            r.lsn,
            r.rec_type as u16,
            r.type_id,
            r.version,
            r.schema_ver,
            hex(r.payload)
        );
    })
    .unwrap();
    s
}

fn segment(dir: &Path) -> PathBuf {
    let segs = wal::segments(dir).unwrap();
    assert_eq!(segs.len(), 1);
    wal::stream_dir(dir).join(format!("{:016x}.wal", segs[0]))
}

/// Zeroes the first block of the flush holding `lsn`: a lost middle flush once later flushes follow.
fn lose_flush_at(dir: &Path, lsn: u64) {
    let path = segment(dir);
    let buf = fs::read(&path).unwrap();
    let at = (BLOCK..buf.len() - 56)
        .step_by(8)
        .find(|&at| wal::decode(&buf[at..]).is_some_and(|(r, _)| r.lsn == lsn))
        .unwrap();
    let block = at / BLOCK * BLOCK;
    OpenOptions::new().write(true).open(&path).unwrap().write_all_at(&[0u8; BLOCK], block as u64).unwrap();
}

#[test]
#[ignore]
fn cxx_reads_a_rust_space_and_refuses_its_lost_middle_flush() {
    let d = TestDir::new("xe-rust");
    init(d.path()).unwrap();
    let mut s = unforked(|| Shard::open(d.path())).unwrap();
    let ids: Vec<_> = (0..20)
        .map(|i| {
            let p = s.create(TYPE_ID, &create_args(1000 + i, 1, b"a@b", b"n"));
            s.wait(p).id
        })
        .collect();
    for round in 0..10 {
        for &id in &ids {
            let p = s.execute(id, OP_DEPOSIT, &amount_args(1 + round, 2), ExecOptions::default());
            let _ = p;
        }
        s.commit();
    }
    drop(s);

    let (ok, cxx) = xengine("read", d.path());
    assert!(ok, "C++ refused a Rust-written space");
    let rust = rust_view(d.path());
    assert_eq!(rust.lines().count(), 1 + 20 + 200);
    assert_eq!(cxx, rust);

    lose_flush_at(d.path(), 100);
    refused_by_both(d.path());
}

/// Both drop the group and leave its LSNs unused, or the other would find a gap.
#[test]
#[ignore]
fn cxx_reads_what_rust_logs_after_a_group_cut_off() {
    let d = TestDir::new("xe-group");
    init(d.path()).unwrap();
    let mut s = unforked(|| Shard::open(d.path())).unwrap();
    let create = |s: &mut Shard, n| {
        for i in 0..n {
            let _ = s.create(TYPE_ID, &create_args(i, 1, b"a@b", b"n"));
        }
        s.commit();
    };
    create(&mut s, 5);
    drop(s);
    let seg = segment(d.path());
    let mut b = fs::read(&seg).unwrap();
    let mut at = (BLOCK..).step_by(8).find(|&at| wal::decode(&b[at..]).is_some()).unwrap();
    for lsn in 1..=5 {
        let len = wal::decode(&b[at..]).unwrap().1;
        if lsn > 2 {
            b[at + 18] = 1; // more of the group follows
            let crc = crc32c(&b[at + 4..at + len]);
            b[at..at + 4].copy_from_slice(&crc.to_le_bytes());
        }
        at += len;
    }
    fs::write(&seg, b).unwrap();

    for (live, lsn) in [(2, 6), (3, 7), (4, 8)] {
        let (objects, end, _) = recover(d.path()).unwrap();
        assert_eq!((objects.len(), end.next_lsn), (live, lsn));
        assert_eq!(xengine("read", d.path()), (true, rust_view(d.path())));
        create(&mut unforked(|| Shard::open(d.path())).unwrap(), 1);
    }
}

#[test]
#[ignore]
fn rust_recovers_a_cxx_space_and_refuses_its_lost_middle_flush() {
    let d = TestDir::new("xe-cxx");
    let (ok, cxx) = xengine("write", d.path());
    assert!(ok, "xengine write failed");
    assert_eq!(cxx.lines().count(), 1 + 12 * 20);

    let rust = rust_view(d.path());
    let (first, rest) = rust.split_once('\n').unwrap();
    let (cfirst, crest) = cxx.split_once('\n').unwrap();
    assert_eq!(rest, crest);
    // Rust raises next_lease above the log's leases (1 here); the rest of the superblock must match.
    let f: Vec<_> = first.split(' ').collect();
    let c: Vec<_> = cfirst.split(' ').collect();
    assert_eq!((f[1], f[3], f[4]), (c[1], c[3], c[4]));
    assert_eq!((c[2], f[2]), ("1", "2"));

    let (objects, end, _) = recover(d.path()).unwrap();
    assert_eq!(end.next_lsn, 241);
    assert_eq!(objects.len(), 20);
    assert!(objects.values().all(|o| o.version == 12 && balance(&o.payload).0 >= 1110));

    lose_flush_at(d.path(), 101);
    refused_by_both(d.path());
}

const SB_BAD: &str = "is missing or has the wrong size";

/// Each engine's space with one superblock file cut short (its first slot still valid), then
/// missing, for each file in turn: both engines refuse, neither reinitializes.
fn superblock_damage_refused_by_both(dir: &Path) {
    for name in ["superblock.a", "superblock.b"] {
        let p = dir.join(name);
        let before = fs::read(&p).unwrap();
        OpenOptions::new().write(true).open(&p).unwrap().set_len(8192).unwrap();
        let refused = || {
            let e = recover(dir).err().expect("Rust recovered a space with a damaged superblock file");
            assert!(format!("{e:?}").contains(&format!("{name} {SB_BAD}")), "{e:?}");
            let (ok, err) = xengine("read", dir);
            assert!(!ok && err.contains(&format!("{name} {SB_BAD}")), "C++: {err}");
        };
        refused();
        assert_eq!(fs::read(&p).unwrap(), before[..8192]);
        fs::remove_file(&p).unwrap();
        refused();
        assert!(!p.exists());
        fs::write(&p, &before).unwrap();
    }
}

#[test]
#[ignore]
fn both_refuse_a_rust_space_with_a_damaged_superblock_file() {
    let d = TestDir::new("xe-sb-rust");
    init(d.path()).unwrap();
    drop(unforked(|| Shard::open(d.path())).unwrap());
    superblock_damage_refused_by_both(d.path());
}

#[test]
#[ignore]
fn both_refuse_a_cxx_space_with_a_damaged_superblock_file() {
    let d = TestDir::new("xe-sb-cxx");
    assert!(xengine("write", d.path()).0);
    superblock_damage_refused_by_both(d.path());
}

const SB_FILE: u64 = 2 * (8192 + (4 << 20));

fn rust_verdict(dir: &Path) -> String {
    match snc_core::check_placement(dir).unwrap() {
        snc_core::Placement::Pass(at) => format!("PASS {} {} {} {}\n", at[0][0], at[1][0], at[0][1], at[1][1]),
        snc_core::Placement::NoDevice => "NO_DEVICE\n".into(),
        snc_core::Placement::Unchecked(why) => format!("UNCHECKED: {why}\n"),
        snc_core::Placement::Fail(why) => format!("FAIL: {why}\n"),
    }
}

fn judged_alike(dir: &Path) -> String {
    let (ok, cxx) = xengine("placement", dir);
    assert!(ok, "{cxx}");
    assert_eq!(rust_verdict(dir), cxx);
    cxx
}

/// Both engines judge the same files the same way: spaces each engine made, sparse files, a slot
/// with no blocks, and (where cp can reflink, as on XFS) shared extents.
#[test]
#[ignore]
fn placement_judged_alike() {
    let d = TestDir::new("xe-place-rs");
    init_with(d.path(), true).unwrap();
    let v = judged_alike(d.path());
    // SNC_PLACEMENT_EXPECT says what this file system must give: pass (ext4, XFS) or unchecked (any other,
    // even one with an extent map such as btrfs).
    match std::env::var("SNC_PLACEMENT_EXPECT").as_deref() {
        Ok("pass") => assert!(v.starts_with("PASS"), "{v}"),
        Ok("unchecked") => assert!(v.starts_with("UNCHECKED: file system type"), "{v}"),
        _ => {}
    }
    let c = TestDir::new("xe-place-cxx");
    let (ok, err) = xengine("write", c.path());
    assert!(ok, "{err}");
    judged_alike(c.path());

    let s = TestDir::new("xe-place-sparse");
    fs::create_dir_all(s.path()).unwrap();
    for n in ["superblock.a", "superblock.b"] {
        OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(s.path().join(n))
            .unwrap()
            .set_len(SB_FILE)
            .unwrap();
    }
    let sparse = judged_alike(s.path());
    let b = OpenOptions::new().write(true).open(s.path().join("superblock.b")).unwrap();
    let a = OpenOptions::new().write(true).open(s.path().join("superblock.a")).unwrap();
    a.write_all_at(&vec![1u8; SB_FILE as usize], 0).unwrap();
    b.write_all_at(&[1u8; 8192], 0).unwrap();
    a.sync_all().unwrap();
    b.sync_all().unwrap();
    let one_slot = judged_alike(s.path());
    if v.starts_with("PASS") {
        assert!(sparse.starts_with("FAIL: superblock.a slot 0 has no device blocks"), "{sparse}");
        assert!(one_slot.starts_with("FAIL: superblock.b slot 1 has no device blocks"), "{one_slot}");
    }

    let copy = d.path().join("copy.a");
    let cp =
        unforked(|| Command::new("cp").arg("--reflink=always").arg(d.path().join("superblock.a")).arg(&copy).status());
    if v.starts_with("PASS") && cp.is_ok_and(|s| s.success()) {
        let shared = judged_alike(d.path());
        assert!(shared.starts_with("FAIL: superblock.a slot 0 shares its blocks"), "{shared}");
    }
}
