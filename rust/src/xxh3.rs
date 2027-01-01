//! XXH3-64 with seed 0 and the default secret (xxHash 0.8), over input that comes in pieces: a checkpoint part's digest.

use crate::id::le64;

const PRIME32: [u64; 3] = [0x9e37_79b1, 0x85eb_ca77, 0xc2b2_ae3d];
const PRIME64: [u64; 5] =
    [0x9e37_79b1_85eb_ca87, 0xc2b2_ae3d_27d4_eb4f, 0x1656_67b1_9e37_79f9, 0x85eb_ca77_c2b2_ae63, 0x27d4_eb2f_1656_67c5];
const SECRET: [u64; 24] = [
    0xbe4b_a423_396c_feb8,
    0x1cad_21f7_2c81_017c,
    0xdb97_9083_e96d_d4de,
    0x1f67_b3b7_a4a4_4072,
    0x78e5_c0cc_4ee6_79cb,
    0x2172_ffcc_7dd0_5a82,
    0x8e24_43f7_7446_08b8,
    0x4c26_3a81_e690_35e0,
    0xcb00_c391_bb52_283c,
    0xa32e_531b_8b65_d088,
    0x4ef9_0da2_9748_6471,
    0xd8ac_dea9_46ef_1938,
    0x3f34_9ce3_3f76_faa8,
    0x1d4f_0bc7_c7bb_dcf9,
    0x3159_b4cd_4be0_518a,
    0x6473_78d9_c97e_9fc8,
    0xc3eb_d334_83ac_c5ea,
    0xeb63_13fa_ffa0_81c5,
    0x49da_f0b7_51dd_0d17,
    0x9e68_d429_2655_16d3,
    0xfca1_477d_58be_162b,
    0xce31_d07a_d1b8_f88f,
    0x2804_1695_8f3a_cb45,
    0x7e40_4bbb_cafb_d7af,
];
const STRIPE: usize = 64;
const BLOCK: usize = 1024;

/// Eight bytes of the secret from any offset.
fn secret(at: usize) -> u64 {
    match (at / 8, 8 * (at % 8)) {
        (i, 0) => SECRET[i],
        (i, bits) => SECRET[i] >> bits | SECRET[i + 1] << (64 - bits),
    }
}

fn fold(a: u64, b: u64) -> u64 {
    let p = u128::from(a) * u128::from(b);
    p as u64 ^ (p >> 64) as u64
}

fn avalanche(h: u64) -> u64 {
    let h = (h ^ (h >> 37)).wrapping_mul(0x1656_6791_9e37_79f9);
    h ^ (h >> 32)
}

fn avalanche64(h: u64) -> u64 {
    let h = (h ^ (h >> 33)).wrapping_mul(PRIME64[1]);
    let h = (h ^ (h >> 29)).wrapping_mul(PRIME64[2]);
    h ^ (h >> 32)
}

fn short(b: &[u8]) -> u64 {
    let n = b.len();
    let le32 = |at: usize| u64::from(u32::from_le_bytes(b[at..at + 4].try_into().unwrap()));
    let mix = |at: usize, s: usize| fold(le64(&b[at..]) ^ secret(s), le64(&b[at + 8..]) ^ secret(s + 8));
    let start = (n as u64).wrapping_mul(PRIME64[0]);
    match n {
        0 => avalanche64(secret(56) ^ secret(64)),
        1..=3 => {
            let v = u64::from(b[0]) << 16 | u64::from(b[n / 2]) << 24 | u64::from(b[n - 1]) | (n as u64) << 8;
            avalanche64(v ^ (SECRET[0] as u32 ^ (SECRET[0] >> 32) as u32) as u64)
        }
        4..=8 => {
            let h = (le32(n - 4) | le32(0) << 32) ^ secret(8) ^ secret(16);
            let h = (h ^ h.rotate_left(49) ^ h.rotate_left(24)).wrapping_mul(0x9fb2_1c65_1e98_df25);
            let h = (h ^ (h >> 35).wrapping_add(n as u64)).wrapping_mul(0x9fb2_1c65_1e98_df25);
            h ^ (h >> 28)
        }
        9..=16 => {
            let (lo, hi) = (le64(b) ^ secret(24) ^ secret(32), le64(&b[n - 8..]) ^ secret(40) ^ secret(48));
            avalanche((n as u64).wrapping_add(lo.swap_bytes()).wrapping_add(hi).wrapping_add(fold(lo, hi)))
        }
        17..=128 => {
            let pair = |i: usize| mix(16 * i, 32 * i).wrapping_add(mix(n - 16 * (i + 1), 32 * i + 16));
            avalanche((0..=(n - 1) / 32).fold(start, |h, i| h.wrapping_add(pair(i))))
        }
        _ => {
            let head = avalanche((0..8).fold(start, |h, i| h.wrapping_add(mix(16 * i, 16 * i))));
            let rest = (8..n / 16).fold(head, |h, i| h.wrapping_add(mix(16 * i, 16 * (i - 8) + 3)));
            avalanche(rest.wrapping_add(mix(n - 16, 119)))
        }
    }
}

type Lanes = [u64; 8];

fn stripe(acc: &mut Lanes, b: &[u8], key: &Lanes) {
    let b: &[[u8; 8]; 8] = b[..STRIPE].as_chunks().0.try_into().unwrap();
    let v = b.map(u64::from_le_bytes);
    for i in 0..8 {
        let k = v[i] ^ key[i];
        acc[i] = acc[i].wrapping_add((k & 0xffff_ffff) * (k >> 32)).wrapping_add(v[i ^ 1]);
    }
}

pub struct Xxh3 {
    acc: Lanes,
    /// The last stripe already taken in, if there is one, and what follows it: at least one byte.
    kept: Vec<u8>,
    taken: usize,
    len: u64,
}

impl Default for Xxh3 {
    fn default() -> Xxh3 {
        let [a, b, c] = PRIME32;
        let [p, q, r, s, t] = PRIME64;
        Xxh3 { acc: [c, p, q, r, s, b, t, a], kept: Vec::new(), taken: 0, len: 0 }
    }
}

impl Xxh3 {
    pub fn update(&mut self, b: &[u8]) {
        self.len += b.len() as u64;
        self.kept.extend_from_slice(b);
        let mut at = self.taken;
        while self.kept.len() - at > BLOCK {
            for (n, s) in self.kept[at..at + BLOCK].as_chunks::<STRIPE>().0.iter().enumerate() {
                stripe(&mut self.acc, s, SECRET[n..n + 8].try_into().unwrap());
            }
            for (a, k) in self.acc.iter_mut().zip(&SECRET[16..]) {
                *a = (*a ^ (*a >> 47) ^ k).wrapping_mul(PRIME32[0]);
            }
            at += BLOCK;
        }
        if at != self.taken {
            self.kept.drain(..at - STRIPE);
            self.taken = STRIPE;
        }
    }

    pub fn finish(mut self) -> u64 {
        if self.len <= 240 {
            return short(&self.kept);
        }
        let rest = &self.kept[self.taken..];
        for (n, s) in rest[..rest.len() - 1].as_chunks::<STRIPE>().0.iter().enumerate() {
            stripe(&mut self.acc, s, SECRET[n..n + 8].try_into().unwrap());
        }
        let last = std::array::from_fn(|i| secret(121 + 8 * i));
        stripe(&mut self.acc, &self.kept[self.kept.len() - STRIPE..], &last);
        let start = self.len.wrapping_mul(PRIME64[0]);
        let pair = |i: usize| fold(self.acc[2 * i] ^ secret(16 * i + 11), self.acc[2 * i + 1] ^ secret(16 * i + 19));
        avalanche((0..4).fold(start, |h, i| h.wrapping_add(pair(i))))
    }
}

pub fn hash(b: &[u8]) -> u64 {
    let mut h = Xxh3::default();
    b.chunks(1 << 20).for_each(|c| h.update(c));
    h.finish()
}

/// The older XXH64, over a cluster's map alone.
pub fn xxh64(b: &[u8], seed: u64) -> u64 {
    let [p1, p2, p3, p4, p5] = PRIME64;
    let round = |acc: u64, v: u64| acc.wrapping_add(v.wrapping_mul(p2)).rotate_left(31).wrapping_mul(p1);
    let (stripes, mut rest) = b.as_chunks::<32>();
    let mut h = seed.wrapping_add(p5);
    if !stripes.is_empty() {
        let mut v = [p1.wrapping_add(p2), p2, 0, p1.wrapping_neg()].map(|p| seed.wrapping_add(p));
        for s in stripes {
            v = std::array::from_fn(|i| round(v[i], le64(&s[8 * i..])));
        }
        h = (0..4).fold(0, |h: u64, i| h.wrapping_add(v[i].rotate_left([1, 7, 12, 18][i])));
        h = v.iter().fold(h, |h, &v| (h ^ round(0, v)).wrapping_mul(p1).wrapping_add(p4));
    }
    h = h.wrapping_add(b.len() as u64);
    while let Some((v, after)) = rest.split_first_chunk() {
        h = (h ^ round(0, u64::from_le_bytes(*v))).rotate_left(27).wrapping_mul(p1).wrapping_add(p4);
        rest = after;
    }
    if let Some((v, after)) = rest.split_first_chunk() {
        h = (h ^ u64::from(u32::from_le_bytes(*v)).wrapping_mul(p1)).rotate_left(23).wrapping_mul(p2).wrapping_add(p3);
        rest = after;
    }
    avalanche64(rest.iter().fold(h, |h, &v| (h ^ u64::from(v).wrapping_mul(p5)).rotate_left(11).wrapping_mul(p1)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(n: usize) -> Vec<u8> {
        (0..n as u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8).collect()
    }

    /// The values are those of the C library's XXH3_64bits.
    #[test]
    fn every_length_hashes_as_the_c_library() {
        let b = input(65536);
        for (n, want) in [
            (0, 0x2d06_8005_38d3_94c2),
            (3, 0xe140_90f5_54a5_ea90),
            (8, 0xcd1c_7f88_482f_caef),
            (16, 0x81e9_eb86_3446_0bb9),
            (128, 0x75ec_a5c5_d559_4884),
            (240, 0x5eb2_467c_8c9e_3969),
            (241, 0x2d43_1e98_4c44_1f15),
            (1024, 0xe99d_ef11_45f1_2936),
            (1025, 0x83cb_a9b3_71e4_e7f4),
            (65536, 0x2060_5b76_cedd_c43b),
        ] {
            assert_eq!(hash(&b[..n]), want, "{n} bytes");
        }
        let all = (0..=4200).fold(0u64, |f, n| (f ^ hash(&b[..n])).wrapping_mul(0x100_0000_01b3));
        assert_eq!(all, 0x3537_86a8_8a9a_1f03);
    }

    #[test]
    fn the_pieces_do_not_matter() {
        let b = input(5000);
        for n in [240, 241, 1024, 1025, 1088, 2049, 5000] {
            for piece in [1, 63, 64, 65, 1000, 1024, 1025] {
                let mut h = Xxh3::default();
                b[..n].chunks(piece).for_each(|c| h.update(c));
                assert_eq!(h.finish(), hash(&b[..n]), "{n} bytes by {piece}");
            }
        }
    }
}
