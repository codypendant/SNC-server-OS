//! Both engines claim the same format 2 (AFR-D-02): each reads the other's superblock and WAL to the
//! same records, and each refuses the other's log with a lost middle flush.
//!
//! Needs the C++ helper (tests/xengine.cpp): SNC_CXX_XENGINE=/path/to/xengine cargo test -- --ignored

use std::fs::{self, OpenOptions};
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use snc_core::account::*;
use snc_core::testdir::TestDir;
use snc_core::wal::{self, BLOCK};
use snc_core::{ExecOptions, Shard, init, recover};

fn xengine(mode: &str, dir: &Path) -> (bool, String) {
    let bin = std::env::var("SNC_CXX_XENGINE").expect("set SNC_CXX_XENGINE to the built xengine");
    let out = Command::new(bin).arg(mode).arg(dir).output().unwrap();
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
    let mut s = Shard::open(d.path()).unwrap();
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

    let good = fs::read(segment(d.path())).unwrap();
    lose_flush_at(d.path(), 100);
    refused_by_both(d.path());
    // The newest flush: only the K2 watermark shows it was acknowledged.
    fs::write(segment(d.path()), &good).unwrap();
    lose_flush_at(d.path(), 220);
    refused_by_both(d.path());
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

    let good = fs::read(segment(d.path())).unwrap();
    lose_flush_at(d.path(), 101);
    refused_by_both(d.path());
    fs::write(segment(d.path()), &good).unwrap();
    lose_flush_at(d.path(), 240);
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
    drop(Shard::open(d.path()).unwrap());
    superblock_damage_refused_by_both(d.path());
}

#[test]
#[ignore]
fn both_refuse_a_cxx_space_with_a_damaged_superblock_file() {
    let d = TestDir::new("xe-sb-cxx");
    assert!(xengine("write", d.path()).0);
    superblock_damage_refused_by_both(d.path());
}
