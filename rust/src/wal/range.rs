//! What a standby is given from a log that is damaged while it is in use: the records as they are on disk, in their order,
//! up to the first that is not whole.

use super::*;
use crate::each::{each, near, scar};
use crate::rng::Rng;
use crate::testdir::TestDir;

const UUID: [u8; 16] = [7; 16];
const STREAM: u16 = 1;

/// A segment: the LSN in its name, its bytes, and where its items are; the LSN of a frame is 0.
#[derive(Clone)]
struct Seg {
    first: u64,
    bytes: Vec<u8>,
    items: Vec<(usize, usize, u64)>,
}

fn log() -> Vec<Seg> {
    let (mut lsn, mut rng) = (1, Rng(5));
    (0..3)
        .map(|n| {
            let mut s = Seg { first: lsn, bytes: vec![0; BLOCK], items: Vec::new() };
            s.bytes[..FILE_HEADER].copy_from_slice(&file_header(MAGIC, STREAM, lsn, &UUID, 90 + n));
            for _ in 0..2 {
                let count = 2 + rng.below(5);
                let f = Frame { first: lsn, last: lsn + count - 1, nonce: 90 + n };
                let mut add = |lsn, size, write: &dyn Fn(&mut [u8])| {
                    let at = s.bytes.len();
                    s.bytes.resize(at + size, 0);
                    write(&mut s.bytes[at..]);
                    s.items.push((at, size, lsn));
                };
                add(0, FRAME, &|b| encode_frame(&f, b));
                for i in 0..count {
                    let payload = vec![lsn as u8; rng.below(if i == 1 { 5000 } else { 90 }) as usize];
                    let r = Record {
                        lsn,
                        rec_type: RecType::Update,
                        type_id: 256,
                        id: ObjectId::new(1, lsn),
                        version: lsn,
                        schema_ver: 1,
                        group_next: i == 0,
                        payload: &payload,
                    };
                    add(lsn, record_size(payload.len()), &|b| _ = encode(&r, b));
                    lsn += 1;
                }
                add(0, FRAME, &|b| encode_frame(&f, b));
                s.bytes.resize(s.bytes.len().next_multiple_of(BLOCK), 0);
            }
            s.bytes.resize(s.bytes.len() + BLOCK, 0);
            s
        })
        .collect()
}

fn damage(segs: &mut Vec<Seg>, alone: bool, rng: &mut Rng) {
    let which = rng.below(segs.len() as u64) as usize;
    let s = &mut segs[which];
    let i = rng.below(s.items.len() as u64) as usize;
    let (at, size, lsn) = s.items[i];
    match rng.below(10) {
        0 => _ = scar(&mut s.bytes, (0, FILE_HEADER), rng),
        1 => {
            // A header that is sound, of another log, stream, format or place in the log.
            let at = [8, 10, 24, 32][rng.below(4) as usize];
            scar(&mut s.bytes, (at, at + 1), rng);
            s.bytes[12..16].fill(0);
            let crc = crc32c(&s.bytes[..FILE_HEADER]);
            s.bytes[12..16].copy_from_slice(&crc.to_le_bytes());
        }
        2 => s.bytes.truncate(at + rng.below(size as u64) as usize),
        3 => drop(segs.remove(which)),
        4 | 5 if lsn != 0 && at + size <= s.bytes.len() => {
            // A record that is sound: with another LSN it is not the next one.
            let field = [(8, 1), (40, 1), (24, 16), (56, 8)][rng.below(4) as usize];
            if field.0 == 8 {
                // Behind other damage, a sound record with a lower LSN could be the next one.
                let other = if alone { near(lsn, rng) } else { lsn + 1 + rng.below(3) };
                s.bytes[at + 8..at + 16].copy_from_slice(&other.to_le_bytes());
            } else if field.0 + field.1 <= size {
                scar(&mut s.bytes, (at + field.0, at + field.0 + field.1), rng);
            }
            let crc = crc32c(&s.bytes[at + 4..at + size]);
            s.bytes[at..at + 4].copy_from_slice(&crc.to_le_bytes());
        }
        _ if at + size <= s.bytes.len() => _ = scar(&mut s.bytes, (at, at + size), rng),
        _ => {}
    }
}

impl Seg {
    /// How many of its items can be read: none of a segment whose header is not this one's, and none after the first that
    /// is not whole, or not what stands there. Only after a flush that could be anything: what follows begins a block.
    fn sound(&self) -> usize {
        let h = [&self.bytes[..12], &[0; 4], &self.bytes[16..FILE_HEADER]].concat();
        let was = file_header(MAGIC, STREAM, self.first, &UUID, le64(&h[16..]));
        if self.bytes[..FILE_HEADER] != was[..] || crc32c(&h) != u32_at(&self.bytes, 12) {
            return 0;
        }
        let damaged = |&(at, size, lsn): &(usize, usize, u64)| {
            let Some(b) = self.bytes.get(at..at + size) else { return true };
            let closes = lsn == 0 && !at.is_multiple_of(BLOCK);
            let fits = || claimed(b).is_some_and(|c| c.0 == size) && le64(&b[8..]) == lsn;
            !closes && (crc32c(&b[4..]) != u32_at(b, 0) || lsn != 0 && !fits())
        };
        self.items.iter().position(damaged).unwrap_or(usize::MAX)
    }
}

/// What is read from `from` up to `to`, and whether that is all.
fn model(segs: &[Seg], from: u64, to: u64) -> (Vec<(u64, Vec<u8>, bool)>, bool) {
    let mut got = Vec::new();
    let Some(at) = segs.iter().rposition(|s| s.first <= from) else { return (got, false) };
    let (mut next, mut open) = (segs[at].first, false);
    for s in &segs[at..] {
        if s.first != next || open || s.sound() == 0 {
            return (got, false);
        }
        for &(at, size, lsn) in s.items.iter().take(s.sound()).filter(|i| i.2 != 0) {
            if next >= to {
                return (got, true);
            }
            let r = &s.bytes[at..at + size];
            open = r[18] & 1 != 0;
            assert_eq!(lsn, next);
            got.push((next, r.to_vec(), open));
            next += 1;
        }
        if next >= to {
            return (got, true);
        }
    }
    (got, false)
}

#[test]
fn a_standby_gets_no_record_that_is_not_whole_or_not_the_next() {
    let whole = log();
    let last = whole[2].items.iter().map(|i| i.2).max().unwrap();
    each(
        |w| {
            let d = TestDir::new(&format!("range{w}"));
            fs::create_dir_all(stream_dir(d.path(), STREAM)).unwrap();
            (d, vec![Seg { first: 0, bytes: Vec::new(), items: Vec::new() }; 3])
        },
        |(d, there), i, rng| {
            let mut segs = whole.clone();
            let times = if i % 16 == 0 { 0 } else { 1 + rng.below(2) };
            for _ in 0..times {
                damage(&mut segs, times == 1, rng);
            }
            for (s, there) in whole.iter().zip(&mut *there) {
                let path = segment_path(d.path(), STREAM, s.first);
                let now = segs.iter().find(|now| now.first == s.first);
                if now.is_none_or(|now| now.bytes != there.bytes) {
                    let _ = fs::remove_file(&path);
                    there.bytes.clear();
                }
                if let Some(now) = now.filter(|now| now.bytes != there.bytes) {
                    fs::write(path, &now.bytes).unwrap();
                    there.bytes.clone_from(&now.bytes);
                }
            }
            let from = 1 + rng.below(last);
            let to = from + 1 + rng.below(last + 2 - from);
            let mut got = Vec::new();
            let all = read_range(d.path(), STREAM, &UUID, from, to, |r, lsn, more| {
                got.push((lsn, r.to_vec(), more));
                true
            });
            let want = model(&segs, from, to);
            assert!((&got, all) == (&want.0, want.1), "{from}..{to}: {} of {}, {all}", got.len(), want.0.len());
        },
    );
}
