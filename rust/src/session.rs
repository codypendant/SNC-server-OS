//! Client sessions (docs/RETRIES.md): an ordinary object of type 1 that remembers its client's last sequenced request.

use std::time::{SystemTime, UNIX_EPOCH};

use crate::id::ObjectId;
use crate::types::TypeDesc;
use crate::xxh3::hash;

pub const TYPE_ID: u32 = 1;
pub const SIZE: usize = 48;
/// In the record's app code: its first field is a request's hash.
const HASHED: u16 = 1;

pub static TYPE: TypeDesc = TypeDesc {
    type_id: TYPE_ID,
    schema_ver: 1,
    initial_size: SIZE,
    max_size: SIZE,
    check: |p| p.len() == SIZE,
    create_op: 1,
    delete_op: None,
    ops: &[], // only the runtime makes, changes and deletes one
    index: None,
    resume: |_| Vec::new(),
};

/// A request's number in a session.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Seq {
    pub session: ObjectId,
    pub n: u64,
}

/// What a sequence number stands for, as a hash that is part of the disk format. Never 0, which builds from before it
/// take for a session without one and answer unchecked.
pub fn request_hash(create: bool, what: u32, target: ObjectId, expected_version: u64, args: &[u8]) -> u64 {
    let mut k = [0; 40];
    k[..4].copy_from_slice(&u32::from(create).to_le_bytes());
    k[4..8].copy_from_slice(&what.to_le_bytes());
    k[8..24].copy_from_slice(&target.to_bytes());
    k[24..32].copy_from_slice(&expected_version.to_le_bytes());
    k[32..].copy_from_slice(&hash(args).to_le_bytes());
    never_zero(&k)
}

fn never_zero(key: &[u8; 40]) -> u64 {
    hash(key).max(1)
}

/// The record. Only a request that succeeded is in it, so its status is always 0.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Session {
    /// None: written before requests were hashed.
    pub request: Option<u64>,
    pub last: u64,
    pub id: ObjectId,
    pub version: u64,
    /// Seconds since 1970.
    pub touched: u32,
}

impl Session {
    /// None: a session from before `OPEN`, which nobody can name.
    pub fn decode(p: &[u8]) -> Option<Session> {
        let long = |at: usize| u64::from_le_bytes(p[at..at + 8].try_into().unwrap());
        let hashed = p[42..44] == HASHED.to_le_bytes();
        (hashed || long(0) == 0).then(|| Session {
            request: hashed.then(|| long(0)),
            last: long(8),
            id: ObjectId::from_bytes(&p[16..32]),
            version: long(32),
            touched: (long(40) >> 32) as u32,
        })
    }

    pub fn encode(&self) -> [u8; SIZE] {
        let mut p = [0; SIZE];
        p[..8].copy_from_slice(&self.request.unwrap_or(0).to_le_bytes());
        p[8..16].copy_from_slice(&self.last.to_le_bytes());
        p[16..32].copy_from_slice(&self.id.to_bytes());
        p[32..40].copy_from_slice(&self.version.to_le_bytes());
        p[42..44].copy_from_slice(&if self.request.is_some() { HASHED } else { 0 }.to_le_bytes());
        p[44..].copy_from_slice(&self.touched.to_le_bytes());
        p
    }
}

pub fn now_s() -> u32 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shared_vectors() {
        let text = include_str!("../../tests/vectors/payloads.hex");
        let vector = |label: &str| {
            let (_, rest) = text.split_once(&format!("# {label}\n")).unwrap();
            let hex: String = rest.lines().take_while(|l| !l.starts_with('#')).collect();
            (0..hex.len() / 2).map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap()).collect::<Vec<u8>>()
        };
        let a = Session::decode(&vector("Session (type 1)")).unwrap();
        let args = [10u64.to_le_bytes(), 7000u64.to_le_bytes()].concat();
        let hash = |version| request_hash(false, 1003, a.id, version, &args);
        for (label, ours) in [
            ("deposit 10 to an account", hash(0)),
            ("the same at version 4", hash(4)),
            ("create an account, no arguments", request_hash(true, 256, ObjectId::NULL, 0, b"")),
        ] {
            assert_eq!(vector(&format!("Request key and hash, {label}"))[40..], ours.to_le_bytes(), "{label}");
        }
        let zero = vector("Request key and hash, whose XXH3 is 0");
        assert_eq!(super::hash(&zero[..40]), 0);
        assert_eq!((never_zero(zero[..40].try_into().unwrap()), &zero[40..]), (1, &1u64.to_le_bytes()[..]));
        assert_eq!(a, Session { request: None, last: 7, id: a.id, version: 4, touched: 1_700_000_000 });
        let b = Session { request: Some(hash(0)), ..a };
        for (label, s) in [("Session (type 1)", a), ("Session with its last request's hash", b)] {
            assert_eq!((Session::decode(&vector(label)), &s.encode()[..]), (Some(s), &vector(label)[..]));
        }
        let mut old = vector("Session (type 1)");
        old[0] = 77;
        assert_eq!(Session::decode(&old), None);
    }
}
