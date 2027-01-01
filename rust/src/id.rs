use std::collections::HashMap;
use std::fmt;
use std::hash::{BuildHasherDefault, Hash, Hasher};
use std::str::FromStr;

const FORMAT: u64 = 0x01;
const LEASE_MASK: u64 = (1 << 56) - 1;

pub const SLOTS: usize = 4096;

/// XXH3-64 of 16 bytes, seed 0: part of the format (include/snc/object_id.h snc_hash64). The constants are the
/// published algorithm's (its secret at 24 to 56, and its final mix).
fn hash16(first: u64, last: u64) -> u64 {
    let lo = first ^ 0x6782_737b_ea42_39b9;
    let hi = last ^ 0xaf56_bc3b_0996_523a;
    let product = u128::from(lo) * u128::from(hi);
    let sum =
        16u64.wrapping_add(lo.swap_bytes()).wrapping_add(hi).wrapping_add(product as u64 ^ (product >> 64) as u64);
    let h = (sum ^ (sum >> 37)).wrapping_mul(0x1656_6791_9e37_79f9);
    h ^ (h >> 32)
}

/// Spec section 1: format byte, 56-bit mint lease, 64-bit sequence. Carries no location.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Debug)]
pub struct ObjectId {
    pub hi: u64,
    pub lo: u64,
}

impl ObjectId {
    pub const NULL: ObjectId = ObjectId { hi: 0, lo: 0 };

    pub fn new(lease: u64, seq: u64) -> ObjectId {
        ObjectId { hi: FORMAT << 56 | (lease & LEASE_MASK), lo: seq }
    }

    pub fn lease(&self) -> u64 {
        self.hi & LEASE_MASK
    }

    /// Where an object lives: the top 12 bits of its hash, one of `SLOTS`.
    pub fn slot(&self) -> u16 {
        (self.hash() >> 52) as u16
    }

    pub(crate) fn hash(&self) -> u64 {
        hash16(self.hi, self.lo)
    }

    pub fn is_null(&self) -> bool {
        *self == Self::NULL
    }

    pub fn to_bytes(self) -> [u8; 16] {
        let mut b = [0; 16];
        b[..8].copy_from_slice(&self.hi.to_le_bytes());
        b[8..].copy_from_slice(&self.lo.to_le_bytes());
        b
    }

    pub fn from_bytes(b: &[u8]) -> ObjectId {
        ObjectId { hi: le64(&b[..8]), lo: le64(&b[8..16]) }
    }
}

pub(crate) fn le64(b: &[u8]) -> u64 {
    u64::from_le_bytes(b[..8].try_into().unwrap())
}

impl Hash for ObjectId {
    fn hash<H: Hasher>(&self, to: &mut H) {
        to.write_u64(ObjectId::hash(self));
    }
}

/// Takes an `ObjectId`'s own hash as it is. Nobody can choose IDs that collide: the server mints them.
#[derive(Default)]
pub struct IdHasher(u64);

impl Hasher for IdHasher {
    fn write(&mut self, _: &[u8]) {
        unreachable!("only for ObjectId");
    }

    fn write_u64(&mut self, hash: u64) {
        // A table takes its tags from the top bits and its places from the low ones; the top 12 are the slot, which all
        // objects of a `Table`'s part share.
        self.0 = hash.rotate_left(32);
    }

    fn finish(&self) -> u64 {
        self.0
    }
}

pub type IdMap<V> = HashMap<ObjectId, V, BuildHasherDefault<IdHasher>>;

impl fmt::Display for ObjectId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:016x}-{:016x}", self.hi, self.lo)
    }
}

impl FromStr for ObjectId {
    type Err = ();

    fn from_str(s: &str) -> Result<ObjectId, ()> {
        let half = |h: &str| {
            if h.len() == 16 && h.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f')) {
                u64::from_str_radix(h, 16).map_err(|_| ())
            } else {
                Err(())
            }
        };
        let (hi, lo) = s.split_once('-').ok_or(())?;
        Ok(ObjectId { hi: half(hi)?, lo: half(lo)? })
    }
}

/// Hands out IDs from one lease; a failed create leaves a harmless gap.
pub(crate) struct Minter {
    lease: u64,
    seq: u64,
}

impl Minter {
    pub fn new(lease: u64) -> Minter {
        Minter { lease, seq: 0 }
    }

    pub fn next(&mut self) -> ObjectId {
        self.seq += 1;
        ObjectId::new(self.lease, self.seq)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hash_is_xxh3() {
        // From xxHash 0.8's XXH3_64bits over the same bytes.
        for (hi, lo, hash) in [
            (0, 0, 0xd0a66a65c7528968),
            (0x0100000000000001, 1, 0x6a08cdd7bbbf771e),
            (0x01ffffffffffffff, u64::MAX, 0x14002167107dc1c0),
            (0x0100000000010000, 123456789, 0x8d6a2df67dd8c11d),
            (0x0123456789abcdef, 0xfedcba9876543210, 0xb5fd91feb4c92044),
        ] {
            assert_eq!(hash16(hi, lo), hash);
            assert_eq!(u64::from(ObjectId { hi, lo }.slot()), hash >> 52);
        }
    }

    #[test]
    fn text_form_round_trips_and_rejects_other_forms() {
        let id = ObjectId::new(3, 1_000_000);
        assert_eq!(id.to_string(), "0100000000000003-00000000000f4240");
        assert_eq!(id.to_string().parse::<ObjectId>(), Ok(id));
        for bad in [
            "0100000000000003-00000000000F4240",
            "0100000000000003_00000000000f4240",
            "100000000000003-00000000000f4240",
            "0100000000000003-00000000000f4240-",
            "+100000000000003-00000000000f4240",
            "",
        ] {
            assert!(bad.parse::<ObjectId>().is_err(), "{bad}");
        }
    }

    #[test]
    fn bytes_are_little_endian_hi_then_lo() {
        let id = ObjectId::new(0x0203, 0x0405);
        let b = id.to_bytes();
        assert_eq!(&b[..8], &[0x03, 0x02, 0, 0, 0, 0, 0, 0x01]);
        assert_eq!(ObjectId::from_bytes(&b), id);
    }
}
