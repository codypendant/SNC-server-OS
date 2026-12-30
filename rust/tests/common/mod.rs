#![allow(dead_code)]

pub mod cxx;
pub mod pair;
pub mod wire;

use std::collections::HashMap;
use std::fs;
use std::ops::Range;
use std::path::{Path, PathBuf};

use snc_core::account::{TYPE_ID, create_args};
use snc_core::testdir::{leases, snapshot};
use snc_core::wal::{BLOCK, RecType, Record, encode, record_size, segments, stream_dir};
use snc_core::{CkptConfig, Intake, ObjectId, Shard};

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

/// Bytes of a record of `account_records`.
pub const RECORD: usize = 256;
pub const FRAME: usize = 72;

/// One record for each LSN, whole and encoded: an account's create, then its updates. `forged`: its e-mail address is
/// a valid log record with a far higher LSN, as a client may send. `grouped`: whether the next record belongs to it.
pub fn account_records(lsns: Range<u64>, forged: bool, grouped: impl Fn(u64) -> bool) -> Vec<Vec<u8>> {
    let record = |lsn, rec_type, version, group_next, payload: &[u8]| {
        let id = ObjectId::new(1, 1);
        let r = Record { lsn, rec_type, type_id: TYPE_ID, id, version, schema_ver: 1, group_next, payload };
        let mut out = vec![0; record_size(payload.len())];
        encode(&r, &mut out);
        out
    };
    let email = if forged { record(1 << 30, RecType::Delete, 1, false, &[]) } else { b"a@b".to_vec() };
    let mut s = Shard::in_memory(&leases(), 1, CkptConfig::default(), Intake::default()).unwrap().remove(0);
    let _ = s.create(TYPE_ID, &create_args(0, 1, &email, b"n"));
    let mut payload = s.objects().next().unwrap().1.payload.clone();
    let of = |lsn: u64| {
        payload[..8].copy_from_slice(&lsn.to_le_bytes()); // the balance
        let r = record(lsn, if lsn == 1 { RecType::Create } else { RecType::Update }, lsn, grouped(lsn), &payload);
        assert_eq!(r.len(), RECORD);
        r
    };
    lsns.map(of).collect()
}

/// `r` with the checksum its bytes ask for.
fn seal(mut r: Vec<u8>) -> Vec<u8> {
    let crc = crc32c(&r[4..]);
    r[..4].copy_from_slice(&crc.to_le_bytes());
    r
}

fn frame(first: u64, last: u64, nonce: &[u8]) -> Vec<u8> {
    let mut f = vec![0; FRAME];
    f[4..8].copy_from_slice(&(FRAME as u32).to_le_bytes());
    f[8..16].copy_from_slice(&first.to_le_bytes());
    f[16] = 6;
    f[52] = 16;
    f[56..64].copy_from_slice(&last.to_le_bytes());
    f[64..].copy_from_slice(nonce);
    seal(f)
}

/// A segment: `head`, its first block, then one flush for each entry, and a MiB not yet written.
pub fn log(head: &[u8], flushes: &[&[Vec<u8>]]) -> Vec<u8> {
    let mut b = head.to_vec();
    let lsn = |r: &Vec<u8>| u64::from_le_bytes(r[8..16].try_into().unwrap());
    for f in flushes {
        let mark = frame(lsn(&f[0]), lsn(f.last().unwrap()), &head[16..24]);
        b.extend(&mark);
        f.iter().for_each(|r| b.extend(r));
        b.extend(&mark);
        b.resize(b.len().next_multiple_of(BLOCK), 0);
    }
    b.resize(b.len() + (1 << 20), 0);
    b
}

/// What recovery must make of a log: refuse it, or read at least these many records, and exactly that many if so said.
#[derive(Clone, Copy, Debug)]
pub enum Expect {
    AtLeast(u64),
    Exactly(u64),
    Refuse,
}

/// Records of the first flush, acknowledged.
const FIRST: u64 = 40;

/// Logs of two flushes, the first acknowledged, and what a crash during the second, larger than any limit of Rust's
/// own, can leave of it; and logs that no crash can leave.
pub fn images(head: &[u8], rng: &mut Rng) -> Vec<(String, Vec<u8>, Expect)> {
    use Expect::*;
    let mut out = Vec::new();
    for (forged, grouped) in [(false, false), (true, false), (true, true)] {
        // Grouped: the second flush is one group.
        let last = if grouped { FIRST + 200 } else { FIRST + 9000 };
        let first = account_records(1..FIRST + 1, forged, |_| false);
        let second = account_records(FIRST + 1..last + 1, forged, |lsn| grouped && lsn < last);
        let whole = log(head, &[&first, &second]);
        let start = log(head, &[&first]).len() - (1 << 20);
        let end = whole.len() - (1 << 20);
        let blocks: Vec<usize> = (start / BLOCK..end / BLOCK).collect();
        assert!(grouped || end - start > 2 << 20);
        let n = blocks.len();
        let mut add = |what: &str, gone: &[usize], expect| {
            let mut b = whole.clone();
            gone.iter().for_each(|&g| b[g * BLOCK..][..BLOCK].fill(0));
            out.push((format!("{what}, forged {forged}, grouped {grouped}, without {gone:?}"), b, expect));
        };
        let some = |rng: &mut Rng, blocks: &[usize]| -> Vec<usize> {
            let keep = rng.below(100);
            blocks.iter().copied().filter(|_| !rng.chance(keep)).collect()
        };
        add("whole", &[], Exactly(last));
        // A group is there whole or not at all.
        let torn = if grouped { Exactly(FIRST) } else { AtLeast(FIRST) };
        for i in 0..12 {
            let at = if i == 0 { n - 1 } else { rng.below(n as u64) as usize };
            add("one block missing", &[blocks[at]], torn);
            add("cut off", &blocks[at..], torn);
            if at > 0 {
                add("only the end", &blocks[..at], torn);
            }
            let gone = [some(rng, &blocks), vec![blocks[at]]].concat();
            add("random blocks", &gone, torn);
        }
        // Damage in the first flush. A frame of the second shows it, or anything else of it as long as the closing
        // frame of the first is there. One copy without either tells nothing (D02-2, D02-3).
        let middle = &blocks[1..n - 1];
        for _ in 0..6 {
            let gone = [vec![1], some(rng, middle)].concat();
            add("first flush damaged", &gone, Refuse);
            let gone = [vec![1, blocks[0], blocks[n - 1]], some(rng, &middle[1..])].concat();
            add("and no frame of the second", &gone, Refuse);
        }
        add("and no closing frame of the first", &[1, blocks[0] - 1, blocks[0], blocks[n - 1]], Exactly(0));
        // A crash leaves nothing behind the flush it cut off. A segment used before would, so none ever is.
        let mut b = whole.clone();
        b[middle[0] * BLOCK..][..BLOCK].fill(0);
        b[end + BLOCK - 1] = 1;
        out.push(("a byte behind a torn flush".into(), b.clone(), Refuse));
        let other = [&head[..16], &[9; 8], &head[24..]].concat();
        let used = log(&other, &[&first, &second]);
        b[end..][..3 * BLOCK].copy_from_slice(&used[BLOCK..][..3 * BLOCK]);
        out.push(("a segment used before".into(), b, Refuse));
        // Only the last record is bad.
        let mut b = whole.clone();
        let at = b.len() - (1 << 20);
        let at = (0..at).rev().step_by(8).map(|at| at / 8 * 8).find(|&at| b[at..].starts_with(second.last().unwrap()));
        b[at.unwrap()] ^= 1;
        out.push(("the last record".into(), b.clone(), if grouped { torn } else { Exactly(last - 1) }));
        b[end] = 1;
        out.push(("the last record, and a byte behind".into(), b, Refuse));
    }
    let first = account_records(1..FIRST + 1, false, |_| false);
    let start = log(head, &[&first]).len() - (1 << 20);
    // Damage at the very end of an acknowledged flush: its closing frame, or the padding behind it.
    for n in [1, 5, 14, 15, 40] {
        let second = account_records(FIRST + 1..FIRST + n + 1, true, |_| false);
        let whole = log(head, &[&first, &second]);
        let close = BLOCK + FRAME + first.len() * RECORD;
        for at in [close + 3, close + FRAME, start - 1] {
            let mut b = whole.clone();
            b[at] ^= 1;
            out.push((format!("byte {at} of an acknowledged flush, then one of {n}"), b, Refuse));
        }
    }
    // The closing frame of the second lies in two blocks.
    let mut second = account_records(FIRST + 1..FIRST + 16, false, |_| false);
    for lsn in FIRST + 16..FIRST + 19 {
        let id = ObjectId::new(1, 3);
        let r = Record {
            lsn,
            rec_type: RecType::Delete,
            type_id: TYPE_ID,
            id,
            version: 1,
            schema_ver: 1,
            group_next: false,
            payload: &[],
        };
        let mut b = vec![0; record_size(0)];
        encode(&r, &mut b);
        second.push(b);
    }
    let mut b = log(head, &[&first, &second]);
    assert_eq!((b.len() - start - (1 << 20)) / BLOCK, 2);
    b[start..][..512].fill(0);
    out.push(("a closing frame over a block's end".into(), b.clone(), Exactly(FIRST)));
    b[start + 2 * BLOCK] = 1;
    out.push(("and a byte behind".into(), b, Refuse));
    second.remove(2);
    out.push(("a record out of sequence".into(), log(head, &[&first, &second]), Exactly(FIRST + 2)));
    // A flush whose first block kept only its first 1,024 bytes, which end with a record. Its second block begins inside
    // a client's bytes, or with a frame and a record of another segment: neither goes on with the log (AFR-R-66).
    let end = FIRST + 18;
    let delete = |lsn, version, rec_type: u8| {
        let mut r = second[second.len() - 1].clone();
        r[8..16].copy_from_slice(&u64::to_le_bytes(lsn));
        r[16] = rec_type;
        r[24..40].copy_from_slice(&ObjectId::new(1, if lsn == end { 1 } else { 3 }).to_bytes());
        r[40..48].copy_from_slice(&u64::to_le_bytes(version));
        seal(r)
    };
    let next = account_records(end..end + 1, false, |_| false).remove(0);
    let foreign = [frame(end, end, &[9; 8]), next].concat();
    for (name, bytes) in [
        ("a client's record", delete(end, u64::MAX, 3)),
        ("a client's record of no known type", delete(end, u64::MAX, 9)),
        ("a frame of another segment", foreign),
    ] {
        let mut records: Vec<_> = (FIRST + 1..end).map(|lsn| delete(lsn, 1, 3)).collect();
        assert_eq!(FRAME + records.concat().len(), 1024);
        records.extend(account_records(end..end + 30, false, |_| false));
        let mut b = log(head, &[&first, &records]);
        b[start + 1024..][..BLOCK - 1024].fill(0);
        b[start + BLOCK..][..bytes.len()].copy_from_slice(&bytes);
        out.push((format!("{name} behind zeros"), b, Exactly(FIRST)));
    }
    out
}

pub fn segment(dir: &Path, stream: u16, first: u64) -> PathBuf {
    stream_dir(dir, stream).join(format!("{first:016x}.wal"))
}

pub fn copy(from: &Path, to: &Path) {
    let _ = fs::remove_dir_all(to);
    fs::create_dir_all(to).unwrap();
    for (p, b) in snapshot(from) {
        let p = to.join(p.strip_prefix(from).unwrap());
        fs::create_dir_all(if b.is_some() { p.parent().unwrap() } else { &p }).unwrap();
        b.inspect(|b| fs::write(p, b).unwrap());
    }
}

/// `from`'s stream 0 as stream `to` of `d`.
pub fn leftover(from: &Path, d: &Path, to: u16) {
    fs::create_dir_all(stream_dir(d, to)).unwrap();
    for first in segments(from, 0).unwrap() {
        let mut b = fs::read(segment(from, 0, first)).unwrap();
        b[10..12].copy_from_slice(&to.to_le_bytes());
        b[12..16].fill(0);
        let crc = crc32c(&b[..48]);
        b[12..16].copy_from_slice(&crc.to_le_bytes());
        fs::write(segment(d, to, first), b).unwrap();
    }
}
