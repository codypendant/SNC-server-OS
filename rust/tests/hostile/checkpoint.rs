//! A checkpoint: its manifest, and the part of each stream (docs/formats/CHECKPOINT.md).

use std::fs;
use std::path::PathBuf;

use crate::common::{Rng, segment};
use crate::log::{State, apply, seal, u64_at};
use crate::{each, judge, near, put, scar, scratch, write};
use snc_core::account::{OP_DEPOSIT, TYPE_ID, amount_args, create_args};
use snc_core::testdir::{TestDir, leases, seg};
use snc_core::wal::{BLOCK, decode, segments};
use snc_core::{ExecOptions, ObjectId, Shard, hash, owner, recover};

const SHARDS: u16 = 2;
/// Where the manifest has the first of the streams' starts, and the table of parts.
const STARTS: usize = 42 + 2 * 4096 + 4;
const ENTRY: usize = 26;

#[derive(Clone)]
struct Files {
    manifest: Vec<u8>,
    parts: [Vec<u8>; 2],
}

struct Worker {
    dir: TestDir,
    real: Files,
    /// Of each stream: its records after the checkpoint's start, and the LSN after its last.
    logs: [(Vec<Vec<u8>>, u64); 2],
}

fn paths(d: &TestDir) -> [PathBuf; 3] {
    ["manifest", "part-000.ckpt", "part-001.ckpt"].map(|n| d.path().join("ckpt/0000000000000002").join(n))
}

fn records(mut b: &[u8]) -> Vec<Vec<u8>> {
    let mut all = Vec::new();
    while let Some((_, n)) = decode(b) {
        all.push(b[..n].to_vec());
        b = &b[n..];
    }
    all
}

fn make(w: u64) -> Worker {
    let dir = scratch("ckpt", w);
    let start = || Shard::start(dir.path(), &leases(), &seg(4 << 20), SHARDS, |_| {}, |_| Box::new(|| {})).unwrap();
    let (mut ckpt, mut shards) = start();
    let work = |s: &mut Shard| {
        for _ in 0..3 {
            let p = s.create(TYPE_ID, &create_args(0, 1, b"a@b", b"n"));
            s.wait(p);
        }
        let some = *s.objects().next().unwrap().0;
        let p = s.execute(some, OP_DEPOSIT, &amount_args(1, 1), ExecOptions::default());
        s.wait(p);
    };
    shards.iter_mut().for_each(work);
    ckpt.take_from(&mut shards);
    shards.iter_mut().for_each(work);
    drop((ckpt, shards));
    let [manifest, a, b] = paths(&dir).map(|p| fs::read(p).unwrap());
    let real = Files { manifest, parts: [a, b] };
    let logs = [0u16, 1].map(|s| {
        let first = u64_at(&real.manifest, STARTS + 8 * usize::from(s));
        let mut found = Vec::new();
        for at in segments(dir.path(), s).unwrap() {
            let b = fs::read(segment(dir.path(), s, at)).unwrap();
            let used = BLOCK + b[BLOCK..].iter().rposition(|&x| x != 0).map_or(0, |n| n + 1);
            write(&segment(dir.path(), s, at), &b[..used.next_multiple_of(BLOCK)]); // without the room for more
            for at in (BLOCK..used).step_by(8) {
                let r = decode(&b[at..]).filter(|(r, _)| r.lsn >= first);
                found.extend(r.map(|(_, n)| b[at..at + n].to_vec()));
            }
        }
        assert_eq!(found.len(), 4);
        let next = u64_at(&found[3], 8) + 1;
        (found, next)
    });
    Worker { dir, real, logs }
}

/// What a start reads if every checksum is right.
fn model(images: &[Vec<Vec<u8>>; 2], logs: &[(Vec<Vec<u8>>, u64); 2]) -> Option<State> {
    let mut all = State::new();
    for (s, (images, (log, next))) in (0u16..).zip(images.iter().zip(logs)) {
        let mut mine = State::new();
        for r in images {
            let id = ObjectId::from_bytes(&r[24..40]);
            let image = r[16..18] == [5, 0] && r[18] <= 1 && r[19] == 0 && u64_at(r, 8) < *next;
            if !image || owner(id, SHARDS) != s || !apply(&mut mine, r) {
                return None;
            }
        }
        assert!(log.iter().all(|r| apply(&mut mine, r)));
        all.extend(mine);
    }
    Some(all)
}

/// A part of `images` under `head`, and the manifest made to agree with it.
fn replace(f: &mut Files, s: usize, images: &[Vec<u8>]) {
    f.parts[s].truncate(BLOCK);
    f.parts[s].extend(images.concat());
    let body = &f.parts[s][BLOCK..];
    let (objects, bytes, digest) = (images.len() as u64, body.len() as u64, hash(body));
    let end = f.manifest.len() - 4;
    let at = end - ENTRY * (2 - s) + 2;
    for (k, v) in [objects, bytes, digest].into_iter().enumerate() {
        put(&mut f.manifest, at + 8 * k, v.to_le_bytes());
    }
    sign(&mut f.manifest);
}

fn sign(b: &mut [u8]) {
    let (body, crc) = b.split_at_mut(b.len() - 4);
    crc.copy_from_slice(&crate::common::crc32c(body).to_le_bytes());
}

/// What was done, and what a start reads then.
fn damage(w: &Worker, f: &mut Files, rng: &mut Rng) -> (String, Option<State>) {
    let good = || model(&[0, 1].map(|s| records(&w.real.parts[s][BLOCK..])), &w.logs);
    let s = rng.below(2) as usize;
    let (m, p) = (f.manifest.len(), f.parts[s].len());
    match rng.below(12) {
        0 => (format!("manifest at {}", scar(&mut f.manifest, (0, m), rng)), None),
        // A field of the manifest, with its checksum made right. Only the epoch is free.
        1 | 2 => {
            let slot = 42 + 2 * rng.below(4096) as usize;
            let parts = m - 4 - 2 * ENTRY;
            let fields = [
                (0, 8),
                (8, 10),
                (10, 18),
                (18, 34),
                (34, 36),
                (36, 40),
                (40, 42),
                (slot, slot + 2),
                (STARTS - 4, STARTS),
                (STARTS, STARTS + 16),
                (STARTS + 16, parts - 4),
                (parts - 4, parts),
                (parts, m - 4),
                (parts, m - 4),
            ];
            let at = fields[rng.below(fields.len() as u64) as usize];
            let to = scar(&mut f.manifest, at, rng);
            sign(&mut f.manifest);
            (format!("manifest field at {to}"), if at.0 == 36 { good() } else { None })
        }
        3 => {
            let size = [rng.below(m as u64), m as u64 + 1 + rng.below(99), m as u64 - 1 - rng.below(99)]
                [rng.below(3) as usize];
            f.manifest.resize(size as usize, rng.next() as u8);
            let signed = size > 4 && rng.chance(50);
            if signed {
                sign(&mut f.manifest);
            }
            (format!("manifest of {size}, signed {signed}"), None)
        }
        4 => {
            let at = scar(&mut f.parts[s], (0, p), rng);
            let unused = (48..BLOCK).contains(&at) && f.parts[s][BLOCK..] == w.real.parts[s][BLOCK..];
            (format!("part {s} at {at}"), if unused { good() } else { None })
        }
        5 => {
            let at = [(0, 8), (8, 10), (10, 12), (16, 24), (24, 32), (32, 48)][rng.below(6) as usize];
            scar(&mut f.parts[s], at, rng);
            seal(&mut f.parts[s][..48], 12);
            (format!("part {s}, header field {}", at.0), None)
        }
        6 => {
            let size = [rng.below(p as u64), p as u64 + 1 + rng.below(999)][rng.below(2) as usize] as usize;
            f.parts[s].resize(size, 0);
            (format!("part {s} of {size}"), None)
        }
        7 => {
            f.parts.swap(0, 1);
            ("parts swapped".into(), None)
        }
        // Other images, with a manifest that agrees.
        _ => {
            let mut images = [0, 1].map(|s| records(&w.real.parts[s][BLOCK..]));
            let k = rng.below(images[s].len() as u64) as usize;
            match rng.below(8) {
                0 => drop(images[s].remove(k)),
                1 => {
                    let r = images[s][k].clone();
                    images[s].push(r);
                }
                2 => images[s].reverse(),
                3 => {
                    let r = images[1 - s][0].clone();
                    images[s].push(r);
                }
                _ => {
                    let r = &mut images[s][k];
                    let (at, n) =
                        [(8, 8), (16, 2), (18, 2), (20, 4), (24, 8), (32, 8), (40, 8), (48, 2), (56, 8), (88, 8)]
                            [rng.below(10) as usize];
                    let v = near(u64_at(r, at), rng).to_le_bytes();
                    r[at..at + n].copy_from_slice(&v[..n]);
                    let broken = rng.chance(10);
                    if !broken {
                        seal(r, 0);
                    }
                    replace(f, s, &images[s]);
                    let same = images[s] == records(&w.real.parts[s][BLOCK..]);
                    let want = if broken && !same { None } else { model(&images, &w.logs) };
                    return (format!("part {s}, image {k}, field {at} is {v:x?}, broken {broken}"), want);
                }
            }
            replace(f, s, &images[s]);
            (format!("part {s}, images changed at {k}"), model(&images, &w.logs))
        }
    }
}

#[test]
fn checkpoint() {
    each(make, |w, i, rng| {
        let mut f = w.real.clone();
        let (what, want) = if i < 16 {
            ("nothing".into(), model(&[0, 1].map(|s| records(&w.real.parts[s][BLOCK..])), &w.logs))
        } else {
            damage(w, &mut f, rng)
        };
        let all = paths(&w.dir);
        write(&all[0], &f.manifest);
        write(&all[1], &f.parts[0]);
        write(&all[2], &f.parts[1]);
        let gone = (i % 64 == 63).then(|| rng.below(3) as usize);
        gone.iter().for_each(|&g| fs::remove_file(&all[g]).unwrap());
        let got = recover(w.dir.path()).map_err(|e| format!("{e:?}"));
        let got = got.map(|(o, _, _)| -> State {
            o.iter().map(|(id, o)| (id.to_bytes(), (o.version, o.payload.clone()))).collect()
        });
        judge(&(what, gone), &want.filter(|_| gone.is_none()), got);
    });
}
