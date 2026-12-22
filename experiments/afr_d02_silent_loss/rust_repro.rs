//! AFR-D-02 cases 1-3 against the Rust core. Not part of the build; run with
//!   cp experiments/afr_d02_silent_loss/rust_repro.rs rust/examples/ && (cd rust && cargo run -q --release --example rust_repro)
use std::fs;
use std::path::{Path, PathBuf};

use snc_core::account::{self, OP_DEPOSIT, TYPE_ID};
use snc_core::testdir::TestDir;
use snc_core::wal::{self, BLOCK};
use snc_core::{ExecOptions, ObjectId, Shard, init};

const DEPOSITS: usize = 8;

fn newest(dir: &Path) -> PathBuf {
    let first = *wal::segments(dir).unwrap().last().unwrap();
    wal::stream_dir(dir).join(format!("{first:016x}.wal"))
}

/// One account (1000) and DEPOSITS acknowledged deposits of 1, each its own commit. Returns the
/// account and the byte offset of each deposit's flush in the newest segment.
fn setup(dir: &Path) -> (ObjectId, Vec<usize>) {
    init(dir).unwrap();
    let mut s = Shard::open(dir).unwrap();
    let c = s.create(TYPE_ID, &account::create_args(1000, 1, b"e", b"n"));
    let id = s.wait(c).id;
    let mut offs = Vec::new();
    for i in 0..DEPOSITS {
        let before = fs::read(newest(dir)).unwrap();
        let p = s.execute(id, OP_DEPOSIT, &account::amount_args(1, 2 + i as u64), ExecOptions::default());
        assert!(s.wait(p).durable);
        let after = fs::read(newest(dir)).unwrap();
        offs.push((0..after.len()).step_by(BLOCK).find(|&o| before[o..o + BLOCK] != after[o..o + BLOCK]).unwrap());
    }
    (id, offs)
}

fn recover(dir: &Path, id: ObjectId, label: &str) {
    match Shard::open(dir) {
        Err(e) => println!("  {label}: REFUSED: {e:?}"),
        Ok(s) => {
            let o = s.objects().find(|(k, _)| **k == id).unwrap().1;
            println!(
                "  {label}: opened, no refusal; balance {} (acknowledged {}), torn_tails {}",
                account::balance(&o.payload).0,
                1000 + DEPOSITS,
                s.torn_tails()
            );
        }
    }
}

fn damage(dir: &Path, off: usize, bytes: &[u8]) {
    let seg = newest(dir);
    let mut b = fs::read(&seg).unwrap();
    b[off..off + bytes.len()].copy_from_slice(bytes);
    fs::write(&seg, b).unwrap();
}

fn main() {
    let d = TestDir::new("d02-1");
    let (id, offs) = setup(d.path());
    println!("Case 1: CRC damage in deposit 3 of {DEPOSITS}, later flushes intact");
    damage(d.path(), offs[2] + 16, &0xdeadbeefu32.to_le_bytes());
    recover(d.path(), id, "case 1");

    let d = TestDir::new("d02-2");
    let (id, offs) = setup(d.path());
    println!("Case 2: deposit 3's whole flush block zeroed, later flushes intact");
    damage(d.path(), offs[2], &[0u8; BLOCK]);
    recover(d.path(), id, "case 2");

    let d = TestDir::new("d02-3");
    let (id, offs) = setup(d.path());
    println!("Case 3: the final acknowledged flush zeroed (lost write)");
    damage(d.path(), offs[DEPOSITS - 1], &[0u8; BLOCK]);
    recover(d.path(), id, "case 3");
}
