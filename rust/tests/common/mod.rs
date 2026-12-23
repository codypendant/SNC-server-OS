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

pub fn crc32c(b: &[u8]) -> u32 {
    let mut c = !0u32;
    for &x in b {
        c ^= x as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { (c >> 1) ^ 0x82f6_3b78 } else { c >> 1 };
        }
    }
    !c
}

/// Damage that stands for a flush which never completed: the K2 watermark stops before it,
/// as it would have.
pub fn set_watermark(dir: &std::path::Path, lsn: u64) {
    let path = snc_core::wal::stream_dir(dir).join("watermark");
    let old = std::fs::read(&path).unwrap();
    let mut out = vec![0u8; 8192];
    for (slot, generation) in out.chunks_mut(4096).zip([2u64, 1]) {
        let mut s = [0u8; 512];
        s[..8].copy_from_slice(b"SNCWMRK1");
        s[8..10].copy_from_slice(&2u16.to_le_bytes());
        s[16..24].copy_from_slice(&generation.to_le_bytes());
        s[24..40].copy_from_slice(&old[24..40]);
        s[40..48].copy_from_slice(&lsn.to_le_bytes());
        s[48..64].copy_from_slice(&old[48..64]);
        let crc = crc32c(&s);
        s[12..16].copy_from_slice(&crc.to_le_bytes());
        slot.chunks_mut(512).for_each(|c| c.copy_from_slice(&s));
    }
    std::fs::write(&path, out).unwrap();
}
