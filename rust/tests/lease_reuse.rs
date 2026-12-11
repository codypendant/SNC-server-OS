//! U-5 residual (docs/AFR_LEASE_REUSE.md): a refused create reports an ObjectID but leaves no WAL
//! record, so recovery from an older superblock copy can mint that ID again. The ignored tests are
//! expected-failure evidence, not proof of a fix: they assert AFR-G-01 and fail today. Run them with
//! `cargo test --test lease_reuse -- --ignored`. A fix rewrites them to its own rule.

use std::fs;
use std::path::{Path, PathBuf};

use snc_core::account::*;
use snc_core::testdir::TestDir;
use snc_core::{ObjectId, Shard, Status, init};

const SEG: u64 = 4 << 20;

fn open(d: &TestDir) -> Shard {
    Shard::open_with(d.path(), SEG).unwrap()
}

fn refused_create(s: &mut Shard) -> ObjectId {
    let p = s.create(TYPE_ID, b"too short");
    let r = s.wait(p);
    assert_eq!(r.status, Status::BadArgs);
    assert!(!r.id.is_null(), "a refused create reports the ID it used up");
    r.id
}

fn good_create(s: &mut Shard) -> ObjectId {
    let p = s.create(TYPE_ID, &create_args(0, 1, b"a@b.c", b"name"));
    let r = s.wait(p);
    assert_eq!(r.status, Status::Ok);
    r.id
}

fn generation(p: &Path) -> u64 {
    fs::read(p).map(|b| u64::from_le_bytes(b[16..24].try_into().unwrap())).unwrap_or(0)
}

fn newest_copy(dir: &Path) -> PathBuf {
    ["superblock.a", "superblock.b"].map(|n| dir.join(n)).into_iter().max_by_key(|p| generation(p)).unwrap()
}

#[test]
fn a_refused_ids_lease_survives_a_clean_restart() {
    let d = TestDir::new("lr-clean");
    init(d.path()).unwrap();
    let mut s = open(&d);
    let x = refused_create(&mut s);
    drop(s);
    let mut s = open(&d);
    assert_ne!(good_create(&mut s), x);
}

#[test]
#[ignore = "expected failure (AFR-R-34): reproduces ObjectID reuse after a damaged newest superblock copy"]
fn a_refused_id_is_never_minted_again_after_the_newest_superblock_is_damaged() {
    let d = TestDir::new("lr-damage");
    init(d.path()).unwrap();
    let mut s = open(&d);
    let x = refused_create(&mut s);
    drop(s);
    let newest = newest_copy(d.path());
    let mut b = fs::read(&newest).unwrap();
    b[41] ^= 1;
    fs::write(&newest, b).unwrap();
    let mut s = open(&d);
    let y = good_create(&mut s);
    assert_ne!(y, x, "ObjectID {x} reported by a refusal was minted again for a new object");
}

#[test]
#[ignore = "expected failure (AFR-R-34): reproduces ObjectID reuse after a lost superblock write (both copies valid)"]
fn a_refused_id_is_never_minted_again_after_a_lost_superblock_write() {
    let d = TestDir::new("lr-lost");
    init(d.path()).unwrap();
    drop(open(&d));
    let before = ["superblock.a", "superblock.b"].map(|n| (d.path().join(n), fs::read(d.path().join(n)).unwrap()));
    let mut s = open(&d);
    let x = refused_create(&mut s);
    drop(s);
    // The device acknowledged the reservation's write and lost it: that copy holds its old bytes again.
    let newest = newest_copy(d.path());
    let (_, old) = before.iter().find(|(p, _)| *p == newest).unwrap();
    fs::write(&newest, old).unwrap();
    let mut s = open(&d);
    let y = good_create(&mut s);
    assert_ne!(y, x, "ObjectID {x} reported by a refusal was minted again for a new object");
}
