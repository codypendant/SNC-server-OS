//! AFR-R-34 (docs/AFR_LEASE_REUSE.md): a refused create leaves no WAL record, so recovery from an
//! older superblock copy can mint its ID again. M1: the refusal answers the null ID, so no ID a client
//! saw is ever minted again.

use std::fs;
use std::path::Path;

use snc_core::account::*;
use snc_core::testdir::{TestDir, leases, seg};
use snc_core::{ObjectId, Shard, Status, init};

const SEG: u64 = 4 << 20;

fn open(d: &TestDir) -> Shard {
    Shard::open_with(d.path(), &leases(), &seg(SEG)).unwrap()
}

fn refused_create(s: &mut Shard) {
    let p = s.create(TYPE_ID, b"too short");
    let r = s.wait(p);
    assert_eq!(r.status, Status::BadArgs);
    assert!(r.id.is_null(), "a refused create answered ID {}", r.id);
}

fn good_create(s: &mut Shard) -> ObjectId {
    let p = s.create(TYPE_ID, &create_args(0, 1, b"a@b.c", b"name"));
    let r = s.wait(p);
    assert_eq!(r.status, Status::Ok);
    r.id
}

const SPACING: usize = 8192 + (4 << 20);

/// Damages both copies of the newest generation (slot g mod 2 of each file): the generation is lost.
fn damage_newest(dir: &Path) {
    let slot_gen = |b: &[u8], k: usize| u64::from_le_bytes(b[k * SPACING + 16..k * SPACING + 24].try_into().unwrap());
    let a = fs::read(dir.join("superblock.a")).unwrap();
    let k = if slot_gen(&a, 0) > slot_gen(&a, 1) { 0 } else { 1 };
    for n in ["superblock.a", "superblock.b"] {
        let mut b = fs::read(dir.join(n)).unwrap();
        b[k * SPACING + 41] ^= 1;
        fs::write(dir.join(n), b).unwrap();
    }
}

#[test]
fn every_refused_create_answers_the_null_id() {
    let d = TestDir::new("lr-null");
    init(d.path(), &leases()).unwrap();
    let mut s = open(&d);
    refused_create(&mut s);
    for (type_id, args) in
        [(77, create_args(0, 1, b"", b"")), (TYPE_ID, vec![0; 185]), (TYPE_ID, create_args(-1, 1, b"", b""))]
    {
        let p = s.create(type_id, &args);
        let r = s.wait(p);
        assert_ne!(r.status, Status::Ok);
        assert!(r.id.is_null(), "{:?} answered ID {}", r.status, r.id);
    }
    let x = good_create(&mut s);
    drop(s);
    let mut s = open(&d);
    assert_ne!(good_create(&mut s), x);
}

#[test]
fn no_answered_id_is_minted_again_after_the_newest_superblock_is_damaged() {
    let d = TestDir::new("lr-damage");
    init(d.path(), &leases()).unwrap();
    let mut s = open(&d);
    refused_create(&mut s);
    let x = good_create(&mut s);
    drop(s);
    damage_newest(d.path());
    let mut s = open(&d);
    let y = good_create(&mut s);
    assert_ne!(y, x, "ObjectID {x} was minted again for a new object");
}

#[test]
fn no_answered_id_is_minted_again_after_a_lost_superblock_write() {
    let d = TestDir::new("lr-lost");
    init(d.path(), &leases()).unwrap();
    drop(open(&d));
    let before = ["superblock.a", "superblock.b"].map(|n| (d.path().join(n), fs::read(d.path().join(n)).unwrap()));
    let mut s = open(&d);
    refused_create(&mut s);
    let x = good_create(&mut s);
    drop(s);
    // The device acknowledged the reservation's write to both files and lost both: they hold their
    // old bytes again.
    for (p, old) in &before {
        fs::write(p, old).unwrap();
    }
    let mut s = open(&d);
    let y = good_create(&mut s);
    assert_ne!(y, x, "ObjectID {x} was minted again for a new object");
}
