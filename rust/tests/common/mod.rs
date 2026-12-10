#![allow(dead_code)]

use std::collections::HashMap;

use snc_core::{ObjectId, Shard};

/// splitmix64: deterministic, seedable, no dependency.
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }

    pub fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }

    pub fn bytes(&mut self, n: usize) -> Vec<u8> {
        (0..n).map(|_| b'a' + self.below(26) as u8).collect()
    }
}

pub fn seed() -> u64 {
    std::env::var("SNC_SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(0x5EED)
}

/// (version, payload) of every live object.
pub fn state(s: &Shard) -> HashMap<ObjectId, (u64, Vec<u8>)> {
    s.objects().map(|(id, o)| (*id, (o.version, o.payload.clone()))).collect()
}
