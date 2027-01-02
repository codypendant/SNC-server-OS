//! The superblock: two files of two copies each (spec section 12).

use std::fs::{self, File, OpenOptions};
use std::os::unix::fs::FileExt;

use crate::common::Rng;
use crate::log::{seal, u64_at};
use crate::{each, near, put, scar, scratch};
use snc_core::testdir::{TestDir, leases};
use snc_core::wal::BLOCK;
use snc_core::{OpenError, Shard, Superblock, init, read_superblock};

const SLOT: usize = 8192;
const SPACING: u64 = 8192 + (4 << 20);
const SIZE: u64 = 2 * SPACING;
const NAMES: [&str; 2] = ["superblock.a", "superblock.b"];

/// One file: its size, None if there is none, and its copies.
#[derive(Clone)]
struct Copies(Option<u64>, [Vec<u8>; 2]);

#[derive(PartialEq, Debug)]
enum Read {
    Refused,
    Nothing,
    Newest(Superblock),
}

/// The fields of a copy that is valid; true: of another format.
fn valid(b: &[u8]) -> Option<(Superblock, bool)> {
    let mut sealed = b.to_vec();
    seal(&mut sealed, 12);
    (b[..8] == *b"SNCSUPR1" && sealed == b).then(|| {
        let n = |at| u64_at(b, at);
        let sb = Superblock {
            flags: n(10) as u16,
            generation: n(16),
            uuid: b[24..40].try_into().unwrap(),
            next_lease: n(40),
            active_ckpt: n(48),
            term: n(56),
            lease_lo: n(64),
            lease_hi: n(72),
            lease_authority: n(80),
        };
        (sb, b[8..10] != [3, 0])
    })
}

fn model(files: &[Copies; 2]) -> Read {
    let mut all: Vec<(Superblock, &[u8])> = Vec::new();
    for Copies(size, slots) in files {
        let size = size.unwrap_or(0);
        if size == BLOCK as u64 && valid(&slots[0][..BLOCK]).is_some() {
            return Read::Refused;
        }
        for (at, b) in [0, SPACING].into_iter().zip(slots) {
            match valid(b).filter(|_| at + SLOT as u64 <= size) {
                Some((_, true)) => return Read::Refused,
                Some((sb, false)) => all.push((sb, b)),
                None => {}
            }
        }
    }
    let Some(newest) = all.iter().map(|c| c.0).max_by_key(|c| c.generation) else { return Read::Nothing };
    let differ = all.iter().any(|a| all.iter().any(|b| a.0.generation == b.0.generation && a.1 != b.1));
    if differ || files.iter().any(|f| f.0 != Some(SIZE)) { Read::Refused } else { Read::Newest(newest) }
}

fn damage(files: &mut [Copies; 2], rng: &mut Rng) -> String {
    let (f, k) = (rng.below(2) as usize, rng.below(2) as usize);
    let b = &mut files[f].1[k];
    let what = match rng.below(8) {
        0 => format!("bytes at {}", scar(b, (0, 88), rng)),
        1 => format!("bytes at {}", scar(b, (0, SLOT), rng)),
        // A field, with its checksum made right.
        2..5 => {
            let at = [0, 8, 10, 16, 24, 32, 40, 48, 56, 64, 72, 80, 88][rng.below(13) as usize];
            let v = near(u64_at(b, at), rng).to_le_bytes();
            if matches!(at, 8 | 10) {
                put(b, at, [v[0], v[1]])
            } else {
                put(b, at, v)
            }
            seal(b, 12);
            format!("field {at} is {v:x?}")
        }
        5 => {
            let from = files[rng.below(2) as usize].1[rng.below(2) as usize].clone();
            files[f].1[k] = from;
            "another copy in its place".into()
        }
        6 => {
            let cut = rng.below(SLOT as u64) as usize;
            b[cut..].fill(0);
            format!("zero from {cut}")
        }
        _ => {
            let size = match rng.below(8) {
                0 => None,
                1 => Some(0),
                2 => Some(BLOCK as u64),
                3 => Some(SIZE + 1 + rng.below(5000)),
                4 => Some(SPACING + rng.below(SLOT as u64)),
                5 => Some(SLOT as u64),
                6 => Some(SIZE - 1),
                _ => Some(rng.below(SIZE)),
            };
            files[f].0 = size;
            if size == Some(BLOCK as u64) && rng.chance(50) {
                let old = &mut files[f].1[0][..BLOCK];
                seal(old, 12); // the layout before the four copies
            }
            format!("size {size:?}")
        }
    };
    format!("{} {k}: {what}; ", NAMES[f])
}

fn open(d: &TestDir, name: &str) -> File {
    OpenOptions::new().read(true).write(true).create(true).truncate(false).open(d.path().join(name)).unwrap()
}

fn save(d: &TestDir, files: &[Copies; 2]) {
    for (name, Copies(size, slots)) in NAMES.iter().zip(files) {
        let Some(size) = *size else {
            let _ = fs::remove_file(d.path().join(name));
            continue;
        };
        let f = open(d, name);
        for (at, b) in [0, SPACING].into_iter().zip(slots) {
            f.write_all_at(b, at).unwrap();
        }
        f.set_len(size).unwrap();
    }
}

#[test]
fn superblock() {
    let make = |w| {
        let dir = scratch("sb", w);
        init(dir.path(), &leases()).unwrap();
        drop(Shard::open(dir.path(), &leases()).unwrap());
        let real = NAMES.map(|n| {
            let copy = |at| {
                let mut b = vec![0; SLOT];
                open(&dir, n).read_exact_at(&mut b, at).unwrap();
                b
            };
            Copies(Some(SIZE), [0, SPACING].map(copy))
        });
        assert!(matches!(model(&real), Read::Newest(_)));
        (dir, real)
    };
    each(make, |(dir, real), _, rng| {
        let mut files = real.clone();
        let what: String = (0..rng.below(5)).map(|_| damage(&mut files, rng)).collect();
        save(dir, &files);
        let got = match read_superblock(dir.path()) {
            Ok(None) => Read::Nothing,
            Ok(Some(sb)) => Read::Newest(sb),
            Err(OpenError::Corrupt(_)) => Read::Refused,
            Err(e) => panic!("{what}: {e:?}"),
        };
        assert_eq!(got, model(&files), "{what}");
    });
}
