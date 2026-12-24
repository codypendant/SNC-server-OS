//! The Rust core has no checkpoints: a superblock that names one must be refused, never read past.
//! Not part of the build; run with
//!   cp experiments/ckpt_stale_image/rust_check.rs rust/examples/ && (cd rust && cargo run -q --release --example rust_check)
//! then remove the copy.
use std::fs::OpenOptions;
use std::os::unix::fs::FileExt;

use snc_core::account::{self, OP_DEPOSIT, TYPE_ID};
use snc_core::testdir::TestDir;
use snc_core::{ExecOptions, Shard, init};

const SLOT: usize = 8192;
const SPACING: u64 = SLOT as u64 + (4 << 20);

fn crc32c(b: &[u8]) -> u32 {
    let mut c = !0u32;
    for &x in b {
        c ^= x as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { (c >> 1) ^ 0x82f6_3b78 } else { c >> 1 };
        }
    }
    !c
}

fn main() {
    let t = TestDir::new("ckstale");
    let dir = t.path();
    init(dir).unwrap();
    {
        let mut s = Shard::open(dir).unwrap();
        let c = s.create(TYPE_ID, &account::create_args(1000, 1, b"e", b"n"));
        let id = s.wait(c).id;
        let p = s.execute(id, OP_DEPOSIT, &account::amount_args(5, 2), ExecOptions::default());
        assert!(s.wait(p).durable);
    }
    // The newest valid copy, re-encoded one generation later with active_ckpt = 2, in both files.
    let mut best: Option<Vec<u8>> = None;
    for name in ["superblock.a", "superblock.b"] {
        let f = OpenOptions::new().read(true).open(dir.join(name)).unwrap();
        for at in [0, SPACING] {
            let mut b = vec![0u8; SLOT];
            f.read_exact_at(&mut b, at).unwrap();
            let mut c = b.clone();
            c[12..16].fill(0);
            let generation = u64::from_le_bytes(b[16..24].try_into().unwrap());
            if &b[..8] == b"SNCSUPR1"
                && crc32c(&c) == u32::from_le_bytes(b[12..16].try_into().unwrap())
                && best.as_ref().is_none_or(|x| u64::from_le_bytes(x[16..24].try_into().unwrap()) < generation)
            {
                best = Some(b);
            }
        }
    }
    let mut b = best.unwrap();
    let generation = u64::from_le_bytes(b[16..24].try_into().unwrap()) + 1;
    b[16..24].copy_from_slice(&generation.to_le_bytes());
    b[48..56].copy_from_slice(&2u64.to_le_bytes());
    b[12..16].fill(0);
    let crc = crc32c(&b);
    b[12..16].copy_from_slice(&crc.to_le_bytes());
    for name in ["superblock.a", "superblock.b"] {
        let f = OpenOptions::new().write(true).open(dir.join(name)).unwrap();
        f.write_all_at(&b, (generation % 2) * SPACING).unwrap();
        f.sync_all().unwrap();
    }
    match Shard::open(dir) {
        Ok(_) => println!("superblock generation {generation} names checkpoint 2: OPENED (not a refusal)"),
        Err(e) => println!("superblock generation {generation} names checkpoint 2: REFUSED: {e:?}"),
    }
}
