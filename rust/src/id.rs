use std::fmt;
use std::str::FromStr;

const FORMAT: u64 = 0x01;
const LEASE_MASK: u64 = (1 << 56) - 1;

/// Spec section 1: format byte, 56-bit mint lease, 64-bit sequence. Carries no location.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default, Debug)]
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
