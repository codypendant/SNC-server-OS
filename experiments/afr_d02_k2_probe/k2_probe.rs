//! K2 gate 2 probe: random damage at the end of the newest segment of the Rust core, counting
//! silent losses (the space opens with fewer than the acknowledged deposits). Not part of the
//! build; run with
//!   cp experiments/afr_d02_k2_probe/k2_probe.rs rust/examples/ && (cd rust && cargo run -q --release --example k2_probe -- 1200)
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

struct Rng(u64);
impl Rng {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        (z ^ (z >> 31)) % n
    }
}

fn main() {
    let trials: u64 = std::env::args().nth(1).and_then(|a| a.parse().ok()).unwrap_or(1200);
    let mut rng = Rng(0x5EED);
    let (mut refused, mut intact, mut silent) = ([0u64; 2], [0u64; 2], [0u64; 2]);
    for t in 0..trials {
        let d = TestDir::new("k2probe");
        let (id, offs) = setup(d.path());
        let seg = newest(d.path());
        let mut b = fs::read(&seg).unwrap();
        // 0 = U-a: one byte flipped in the newest flush's block; 1 = U-b: zeroed from the start of
        // flush k (k drawn from all eight) to the end of the segment.
        let kind = (t % 2) as usize;
        if kind == 0 {
            b[offs[DEPOSITS - 1] + rng.below(256) as usize] ^= 1 << rng.below(8);
        } else {
            let k = rng.below(DEPOSITS as u64) as usize;
            let from = offs[k] + 512 * rng.below(8) as usize;
            b[from..].fill(0);
        }
        fs::write(&seg, b).unwrap();
        match Shard::open(d.path()) {
            Err(_) => refused[kind] += 1,
            Ok(s) => {
                let bal = s.objects().find(|(k, _)| **k == id).map(|(_, o)| account::balance(&o.payload).0);
                if bal == Some(1000 + DEPOSITS as i64) { intact[kind] += 1 } else { silent[kind] += 1 }
            }
        }
    }
    for (k, name) in ["U-a (byte in newest flush)", "U-b (zeroed to the end)"].iter().enumerate() {
        println!("{name}: refused {}, opened intact {}, SILENT LOSS {}", refused[k], intact[k], silent[k]);
    }
}
