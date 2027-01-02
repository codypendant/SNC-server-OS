//! The log. A small model of docs/WAL_FORMAT_V1.md reads the records and frames as they were made, not their bytes.

use std::collections::HashMap;
use std::fs;

use crate::common::{FRAME, RECORD, Rng, account_records, crc32c, segment};
use crate::{each, judge, near, put, scar, scratch, write};
use snc_core::account::{PAYLOAD_LEN, TYPE_ID};
use snc_core::testdir::{TestDir, leases};
use snc_core::wal::{BLOCK, RECORD_HEADER};
use snc_core::{ObjectId, Shard, init, recover};

pub type State = HashMap<[u8; 16], (u64, Vec<u8>)>;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    /// Its first and last LSN; whether it has the segment's nonce.
    Frame(u64, u64, bool),
    Record,
    /// No valid record or frame any more.
    Junk,
}

#[derive(Clone, Debug)]
struct Item {
    kind: Kind,
    /// Whether its bytes are.
    there: bool,
    at: usize,
    b: Vec<u8>,
}

#[derive(Clone)]
struct Seg {
    first: u64,
    head: Vec<u8>,
    flushes: Vec<Vec<Item>>,
    /// Written behind the last flush.
    tail: Vec<u8>,
}

pub fn u64_at(b: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(b[at..at + 8].try_into().unwrap())
}

pub fn seal(b: &mut [u8], at: usize) {
    put(b, at, [0; 4]);
    let crc = if at == 0 { crc32c(&b[4..]) } else { crc32c(b) };
    put(b, at, crc.to_le_bytes());
}

impl Seg {
    /// Gives every item its place, and returns the bytes.
    fn lay(&mut self) -> Vec<u8> {
        let mut b = self.head.clone();
        for f in &mut self.flushes {
            for i in f {
                (i.at, i.there) = (b.len(), true);
                b.extend(&i.b);
            }
            b.resize(b.len().next_multiple_of(BLOCK), 0);
        }
        b.extend(&self.tail);
        b
    }

    fn items(&self) -> Vec<&Item> {
        self.flushes.iter().flatten().filter(|i| i.there && i.kind != Kind::Junk).collect()
    }
}

fn frame(first: u64, last: u64, head: &[u8]) -> Item {
    let mut b = vec![0; FRAME];
    put(&mut b, 4, 72u32.to_le_bytes());
    put(&mut b, 8, first.to_le_bytes());
    b[16] = 6;
    b[52] = 16;
    put(&mut b, 56, last.to_le_bytes());
    b[64..].copy_from_slice(&head[16..24]);
    seal(&mut b, 0);
    Item { kind: Kind::Frame(first, last, true), at: 0, there: true, b }
}

/// One or two segments of a few flushes: creates, updates and deletes of a few accounts, some in groups.
fn base(head: &[u8], account: &[u8], rng: &mut Rng) -> Vec<Seg> {
    let (mut lsn, mut version) = (1, [0u64; 4]);
    (0..1 + rng.below(2))
        .map(|_| {
            let mut head = head.to_vec();
            put(&mut head, 16, rng.next().to_le_bytes());
            put(&mut head, 24, u64::to_le_bytes(lsn));
            put(&mut head, 12, [0; 4]);
            let crc = crc32c(&head[..48]);
            put(&mut head, 12, crc.to_le_bytes());
            let first = lsn;
            let flushes = (0..1 + rng.below(4)).map(|_| {
                let n = 1 + rng.below(20);
                let mut f: Vec<Item> = (0..n)
                    .map(|k| {
                        let a = rng.below(4) as usize;
                        version[a] += 1;
                        let gone = rng.chance(10);
                        let mut b = if gone { account[..RECORD_HEADER].to_vec() } else { account.to_vec() };
                        let size = b.len() as u32;
                        put(&mut b, 4, size.to_le_bytes());
                        put(&mut b, 8, (lsn + k).to_le_bytes());
                        b[16] = if gone { 3 } else { 1 + u8::from(version[a] > 1) };
                        b[18] = u8::from(k + 1 < n && rng.chance(20));
                        b[24..40].copy_from_slice(&ObjectId::new(1, 1 + a as u64).to_bytes());
                        put(&mut b, 40, version[a].to_le_bytes());
                        if gone {
                            put(&mut b, 52, [0; 4]);
                        } else {
                            put(&mut b, 56, rng.next().to_le_bytes());
                        }
                        seal(&mut b, 0);
                        Item { kind: Kind::Record, at: 0, there: true, b }
                    })
                    .collect();
                let mark = frame(lsn, lsn + n - 1, &head);
                lsn += n;
                f.insert(0, mark.clone());
                f.push(mark);
                f
            });
            let flushes = flushes.collect();
            Seg { first, head, flushes, tail: vec![0; 2 * BLOCK] }
        })
        .collect()
}

/// What a start makes of a stream: None, it refuses.
fn model(segs: &[(Seg, Vec<u8>)]) -> Option<(u64, State)> {
    let (mut next, mut state, mut bad) = (1, State::new(), false);
    for (s, b) in segs {
        if s.first != next {
            return None;
        }
        let (mut off, mut group) = (BLOCK, Vec::new());
        let items = s.items();
        while off < b.len() {
            match items.iter().find(|i| i.at == off) {
                Some(Item { kind: Kind::Frame(..), .. }) => off += FRAME,
                Some(i) => {
                    if u64_at(&i.b, 8) != next {
                        break;
                    }
                    if !(1..=3).contains(&u16::from_le_bytes([i.b[16], i.b[17]])) || i.b[18] > 1 || i.b[19] != 0 {
                        return None;
                    }
                    (next, off) = (next + 1, off + i.b.len());
                    group.push(&i.b);
                    if i.b[18] == 0 {
                        group.drain(..).for_each(|r| bad |= !apply(&mut state, r));
                    }
                }
                None => {
                    let end = ((off / BLOCK + 1) * BLOCK).min(b.len());
                    let there = items.iter().find(|i| i.at == end).map(|i| i.kind);
                    if b[off..end].iter().any(|&x| x != 0)
                        || off % BLOCK == 0
                        || !matches!(there, Some(Kind::Frame(_, _, true)))
                    {
                        break;
                    }
                    off = end;
                }
            }
        }
        // What one flush cannot leave behind shows that an acknowledged record is gone.
        let frames = items.iter().filter_map(|i| match i.kind {
            Kind::Frame(first, last, true) if last >= first => Some((i.at, first, last)),
            _ => None,
        });
        if frames.clone().any(|(_, first, _)| first > next) {
            return None;
        }
        let ours: Vec<_> = frames.filter(|&(at, first, last)| at >= off && first <= next && next <= last).collect();
        if let Some((at, _, _)) = ours.first() {
            let after = (at + FRAME).next_multiple_of(BLOCK).min(b.len());
            if ours.len() > 1 || b[after..].iter().any(|&x| x != 0) {
                return None;
            }
        }
    }
    (!bad).then_some((next, state))
}

pub fn apply(state: &mut State, r: &[u8]) -> bool {
    let (id, version) = (r[24..40].try_into().unwrap(), u64_at(r, 40));
    let newer = state.get(&id).is_none_or(|o| o.0 < version);
    if r[16] == 3 {
        if newer {
            state.remove(&id);
        }
        return true;
    }
    let p = &r[RECORD_HEADER..RECORD_HEADER + u32::from_le_bytes(r[52..56].try_into().unwrap()) as usize];
    let entries = |at| usize::from(u16::from_le_bytes([p[at], p[at + 1]]));
    let whole = p.len() >= PAYLOAD_LEN
        && p[32] <= 64
        && p[33] <= 96
        && p.len() == PAYLOAD_LEN + 32 * (entries(36) + entries(38));
    if r[20..24] != TYPE_ID.to_le_bytes() || r[48..50] != [1, 0] || !whole {
        return false;
    }
    if newer {
        state.insert(id, (version, p.to_vec()));
    }
    true
}

/// Another value in one field, and the checksum made right again.
fn set_field(i: &mut Item, rng: &mut Rng) -> String {
    const FIELDS: [(usize, usize); 9] = [(4, 4), (8, 8), (16, 2), (18, 2), (20, 4), (24, 8), (40, 8), (48, 2), (52, 4)];
    let in_frame = matches!(i.kind, Kind::Frame(..));
    let (at, n) = match rng.below(12) {
        k @ 0..9 => FIELDS[k as usize],
        _ if in_frame => [(56, 8), (64, 8)][rng.below(2) as usize],
        _ if i.b.len() > RECORD_HEADER => {
            (RECORD_HEADER + 8 * rng.below(6.min((i.b.len() as u64 - 56) / 8)) as usize, 8)
        }
        _ => (18, 2),
    };
    let mut v = [0; 8];
    v[..n].copy_from_slice(&i.b[at..at + n]);
    let v = match (at, rng.chance(50)) {
        (16, true) => 1 + rng.below(7),
        _ => near(u64::from_le_bytes(v), rng),
    };
    i.b[at..at + n].copy_from_slice(&v.to_le_bytes()[..n]);
    seal(&mut i.b, 0);
    i.kind = kind(&i.b, i.kind);
    format!("{at} is {v:x}")
}

/// What an item is once a field of it was set.
fn kind(b: &[u8], was: Kind) -> Kind {
    let num = |at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap()) as usize;
    let sizes = num(4) == b.len() && num(52) <= 1 << 20 && (RECORD_HEADER + num(52)).next_multiple_of(8) == b.len();
    if let Kind::Frame(..) = was
        && b[16..18] == [6, 0]
        && num(4) == FRAME
        && num(52) == 16
    {
        return Kind::Frame(u64_at(b, 8), u64_at(b, 56), false);
    }
    if sizes { Kind::Record } else { Kind::Junk }
}

/// One damage, to what the records say or to the bytes they became, and what was done.
fn damage(segs: &mut [(Seg, Vec<u8>)], bytes: bool, rng: &mut Rng) -> String {
    let at = rng.below(segs.len() as u64) as usize;
    let (s, b) = &mut segs[at];
    if s.flushes.is_empty() || b.len() == BLOCK {
        return "nothing".into();
    }
    let f = rng.below(s.flushes.len() as u64) as usize;
    let what = match if bytes { 4 + rng.below(4) } else { rng.below(4) } {
        // A field, with its checksum made right.
        0..3 => {
            let i = rng.below(s.flushes[f].len() as u64) as usize;
            let nonce = s.head[16..24].to_vec();
            let i = &mut s.flushes[f][i];
            let what = set_field(i, rng);
            if let Kind::Frame(a, z, _) = i.kind {
                i.kind = Kind::Frame(a, z, i.b[64..] == nonce);
            }
            *b = s.lay();
            format!("field {what} at {}", i_at(s, f))
        }
        // Flushes in the wrong order, twice, or gone.
        3 => {
            let g = rng.below(s.flushes.len() as u64) as usize;
            let what = rng.below(3);
            match what {
                0 => s.flushes.swap(f, g),
                1 => s.flushes.insert(g, s.flushes[f].clone()),
                _ => drop(s.flushes.remove(f)),
            }
            *b = s.lay();
            format!("flush {f}, {g}: {}", ["swapped", "twice", "gone"][what as usize])
        }
        // Cut short, or zero from there on.
        4 => {
            let cut = BLOCK + rng.below((b.len() - BLOCK) as u64) as usize;
            let old = b.clone();
            b.truncate(cut);
            let zero = rng.chance(50);
            if zero {
                b.resize(old.len(), 0);
            }
            look(s, b);
            format!("cut at {cut}, zero {zero}")
        }
        // Something behind the end.
        5 => {
            let used = b.len() - s.tail.len().min(b.len() - BLOCK);
            let end = b.len();
            let at = scar(b, (used, end), rng);
            look(s, b);
            format!("tail at {at}")
        }
        _ => {
            let end = b.len();
            let at = scar(b, (BLOCK, end), rng);
            look(s, b);
            format!("bytes at {at}")
        }
    };
    format!("segment {at}: {what}; ")
}

fn i_at(s: &Seg, f: usize) -> usize {
    s.flushes.get(f).map_or(0, |f| f[0].at)
}

/// Which items are still there.
fn look(s: &mut Seg, b: &[u8]) {
    for i in s.flushes.iter_mut().flatten() {
        i.there = b.get(i.at..i.at + i.b.len()) == Some(&i.b);
    }
}

struct Worker {
    dir: TestDir,
    head: Vec<u8>,
    account: Vec<u8>,
    base: (u64, Vec<(Seg, Vec<u8>)>),
}

fn read(d: &TestDir) -> Result<(u64, State), String> {
    let (objects, ends, _) = recover(d.path()).map_err(|e| format!("{e:?}"))?;
    Ok((ends[0].next_lsn, objects.iter().map(|(id, o)| (id.to_bytes(), (o.version, o.payload.clone()))).collect()))
}

#[test]
fn log() {
    let make = |w| {
        let dir = scratch("log", w);
        init(dir.path(), &leases()).unwrap();
        drop(Shard::open(dir.path(), &leases()).unwrap());
        let head = fs::read(segment(dir.path(), 0, 1)).unwrap()[..BLOCK].to_vec();
        let account = account_records(1..2, false, |_| false).remove(0);
        assert_eq!(account.len(), RECORD);
        Worker { dir, head, account, base: (u64::MAX, Vec::new()) }
    };
    each(make, |w, i, rng| {
        let Worker { dir, head, account, base: (of, good) } = w;
        if *of != i / 256 {
            *of = i / 256;
            fs::remove_dir_all(dir.path().join("wal/s000")).unwrap();
            fs::create_dir(dir.path().join("wal/s000")).unwrap();
            let segs = base(head, account, &mut Rng(*of));
            *good = segs
                .into_iter()
                .map(|mut s| {
                    let b = s.lay();
                    (s, b)
                })
                .collect();
            judge(&"untouched", &model(good), {
                save(dir, good);
                read(dir)
            });
        }
        let mut segs = good.clone();
        let mut what = String::new();
        let header = rng.chance(5);
        let want = if header {
            let (s, b) = &mut segs[rng.below(good.len() as u64) as usize];
            header_damage(s, b, rng, &mut what)
        } else {
            let (made, bytes) = [(1, 0), (0, 1), (1, 1), (2, 0), (0, 2)][rng.below(8).min(4) as usize];
            (0..made).for_each(|_| what += &damage(&mut segs, false, rng));
            (0..bytes).for_each(|_| what += &damage(&mut segs, true, rng));
            true
        };
        let want = if want { model(&segs) } else { None };
        save(dir, &segs);
        judge(&what, &want, read(dir));
    });
}

fn save(d: &TestDir, segs: &[(Seg, Vec<u8>)]) {
    segs.iter().for_each(|(s, b)| write(&segment(d.path(), 0, s.first), b));
}

/// Damage in a segment's first block. False: a start must refuse it.
fn header_damage(s: &mut Seg, b: &mut Vec<u8>, rng: &mut Rng, what: &mut String) -> bool {
    match rng.below(4) {
        0 => {
            let cut = 1 + rng.below(BLOCK as u64 - 1) as usize;
            *what = format!("header cut at {cut}");
            b.truncate(cut);
            false
        }
        1 => {
            *what = format!("unused header byte {}", scar(b, (48, BLOCK), rng));
            true
        }
        2 => {
            *what = format!("header byte {}", scar(b, (0, 48), rng));
            false
        }
        _ => {
            let (at, n) = [(0, 8), (8, 2), (10, 2), (16, 8), (24, 8), (32, 8), (40, 8)][rng.below(7) as usize];
            let old = b[at..at + n].to_vec();
            scar(b, (at, at + n), rng);
            put(b, 12, [0; 4]);
            let crc = crc32c(&b[..48]);
            put(b, 12, crc.to_le_bytes());
            *what = format!("header field {at} is {:x?}, not {old:x?}", &b[at..at + n]);
            if at == 16 {
                let frames = s.flushes.iter_mut().flatten();
                frames.for_each(|i| {
                    if let Kind::Frame(a, z, _) = i.kind {
                        i.kind = Kind::Frame(a, z, false)
                    }
                });
            }
            at == 16
        }
    }
}
