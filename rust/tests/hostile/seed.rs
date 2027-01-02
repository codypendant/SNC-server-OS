//! Seeding: what a node makes of a request for its checkpoint, and what a new standby makes of the files it gets.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::{fs, thread};

use crate::common::Rng;
use crate::common::wire::{call, frame};
use crate::log::{State, u64_at};
use crate::server::{SHARDS, Server, dial, until_closed};
use crate::{LIMIT, each, near, put, scar, scratch};
use snc_core::account::{TYPE_ID, create_args};
use snc_core::testdir::{ID, TestDir, free_ports, leases, seg};
use snc_core::{Config, ObjectId, Shard, Status, read_history, read_superblock, recover};

const REQUEST: usize = 32;
const HEADER: usize = 80;
const FILE: usize = 16;

fn id_of(s: &Server) -> ([u8; 16], u64) {
    let sb = read_superblock(s.dir.path()).unwrap().unwrap();
    (sb.uuid, sb.lease_authority)
}

fn request(uuid: [u8; 16], authority: u64) -> Vec<u8> {
    [b"SNCSEED4", &uuid[..], &authority.to_le_bytes()].concat()
}

/// A server with a few accounts in its last checkpoint, where it seeds from, and what it sends.
fn source(tag: &str) -> (Server, u16, Vec<u8>) {
    let port = free_ports(1);
    let s = Server::start(tag, &["--seed-port", &port.to_string(), "--checkpoint-s", "0.1"]);
    let mut c = dial(s.port);
    for _ in 0..20 {
        let r = call(&mut c, frame(2, 0, TYPE_ID, 0, ObjectId::NULL, 0, &create_args(5, 1, b"a@b", b"n")));
        assert_eq!(r.status, Status::Ok as u16);
    }
    let (uuid, authority) = id_of(&s);
    let b = loop {
        let mut c = dial(port);
        c.write_all(&request(uuid, authority)).unwrap();
        let b = files(&mut c);
        c.write_all(&[1]).unwrap();
        // It has them all.
        if b.windows(3).filter(|w| w == b"a@b").count() == 20 {
            break b;
        }
        thread::sleep(std::time::Duration::from_millis(50));
    };
    (s, port, b)
}

/// A whole seed.
fn files(c: &mut TcpStream) -> Vec<u8> {
    let mut b = vec![0; HEADER];
    c.read_exact(&mut b).unwrap();
    for _ in 0..u32::from_le_bytes(b[12..16].try_into().unwrap()) {
        let at = b.len();
        b.resize(at + FILE, 0);
        c.read_exact(&mut b[at..]).unwrap();
        let more = u64::from(b[at]) + u64_at(&b, at + 8);
        assert_eq!(c.take(more).read_to_end(&mut b).unwrap() as u64, more);
    }
    b
}

fn change(b: &mut [u8], fields: &[(usize, usize)], rng: &mut Rng) {
    let (at, n) = fields[rng.below(fields.len() as u64) as usize];
    let mut v = [0; 8];
    v[..n].copy_from_slice(&b[at..at + n]);
    b[at..at + n].copy_from_slice(&near(u64::from_le_bytes(v), rng).to_le_bytes()[..n]);
}

/// What asks a node for its checkpoint.
#[test]
fn seed_requests() {
    let (s, port, _) = source("seeds");
    let (uuid, authority) = id_of(&s);
    let real = request(uuid, authority);
    each(
        |_| (),
        |(), i, rng| {
            let mut r = real.clone();
            for _ in 0..1 + rng.below(2) {
                if rng.chance(20) {
                    scar(&mut r, (0, REQUEST), rng);
                } else {
                    change(&mut r, &[(0, 8), (8, 8), (16, 8), (24, 8)], rng);
                }
            }
            match rng.below(20) {
                0 => r.truncate(rng.below(REQUEST as u64) as usize),
                1 => r[8..24].fill(0), // any space
                2 => r.extend([7; 40]),
                _ => {}
            }
            let known = r.len() >= 8 && r[..8] == real[..8];
            let why = match () {
                _ if !known || r.len() < REQUEST => None,
                _ if r[8..24] != uuid && r[8..24] != [0; 16] => Some(1u32),
                _ if r[24..REQUEST] != real[24..] => Some(4),
                _ => Some(0),
            };
            if why == Some(0) {
                // The files go to one after another; it may break off anywhere.
                let mut c = dial(port);
                c.write_all(&r).unwrap();
                let all = files(&mut c);
                assert!(all[..12] == [&b"SNCSEED4"[..], &[0; 4]].concat() && all[16..32] == uuid, "{r:x?}");
                return;
            }
            // One that says too little is closed after a second.
            let said = until_closed(port, &[&r], r.len() >= REQUEST || i % 4096 != 7);
            match why {
                None => assert!(said.is_empty(), "{r:x?}: {said:x?}"),
                Some(why) => {
                    let head = [&b"SNCSEED4"[..], &why.to_le_bytes(), &[0; 4], &uuid].concat();
                    assert!(
                        said.len() == HEADER && said[..32] == head && said[72..] == real[24..],
                        "{r:x?}: {said:x?}"
                    );
                }
            }
        },
    );
    s.end();
}

/// A standby's start, and the node that it asks.
struct Worker {
    dir: TestDir,
    cfg: Config,
    give: SyncSender<Vec<u8>>,
}

/// Answers each connection with the next of these, and hears it out.
fn give(l: TcpListener, all: Receiver<Vec<u8>>, request: Vec<u8>) {
    for b in all {
        let (mut c, _) = l.accept().unwrap();
        c.set_read_timeout(Some(LIMIT)).unwrap();
        let mut asked = [0; REQUEST];
        c.read_exact(&mut asked).unwrap();
        assert_eq!(asked, request[..]);
        let _ = c.write_all(&b);
        let _ = c.shutdown(std::net::Shutdown::Write);
        let _ = c.read(&mut [0]);
    }
}

fn read(dir: &TestDir) -> State {
    let (found, _, _) = recover(dir.path()).unwrap();
    found.iter().map(|(id, o)| (id.to_bytes(), (o.version, o.payload.clone()))).collect()
}

/// Where each file's head is, and the end.
fn heads(b: &[u8]) -> Vec<usize> {
    let mut all = vec![HEADER];
    while all[all.len() - 1] < b.len() {
        let at = all[all.len() - 1];
        all.push(at + FILE + usize::from(b[at]) + u64_at(b, at + 8) as usize);
    }
    all
}

/// Damages a seed. Whether a standby may take it: None, if it holds the same objects.
fn damage(b: &mut Vec<u8>, rng: &mut Rng) -> (String, Option<bool>) {
    let real = b.clone();
    let heads = heads(b);
    let one = heads[rng.below(heads.len() as u64 - 1) as usize];
    let name = one + FILE..one + FILE + usize::from(b[one]);
    match rng.below(7) {
        0..2 => {
            const FIELDS: [(usize, usize); 10] =
                [(0, 8), (8, 4), (12, 4), (16, 8), (24, 8), (32, 8), (40, 8), (48, 8), (56, 8), (72, 8)];
            change(b, &FIELDS, rng);
            let same = |from: usize, to: usize| b[from..to] == real[from..to];
            // IDs from a primary's own counter are no one's, and of any block a start also sees what is in use.
            let lease = u64_at(b, 40);
            let fits = same(0, 40) && same(72, 80) && u64_at(b, 48) != u64::MAX;
            (
                format!("header {:x?}", &b[..HEADER]),
                if fits && !same(40, 48) { Some(!(2..=1 << 32).contains(&lease)) } else { Some(fits) },
            )
        }
        2 => {
            change(b, &[(one, 4), (one + 4, 4), (one + 8, 8)], rng);
            let fits = b[one..one + 4] == real[one..one + 4] && b[one + 8..one + FILE] == real[one + 8..one + FILE];
            (format!("head of the file at {one}"), Some(fits))
        }
        3 => {
            match rng.below(4) {
                0 => b[name.start] = b'.',
                1 => b[name.start + 3] = b'/',
                2 => b[name.start..name.start + 3].copy_from_slice(b"../"),
                _ => drop(scar(b, (name.start, name.end), rng)),
            }
            let fits = *b == real;
            (format!("name at {}: {:?}", name.start, String::from_utf8_lossy(&b[name.clone()])), Some(fits))
        }
        4 => {
            b.truncate(rng.below(b.len() as u64) as usize);
            (format!("cut at {}", b.len()), Some(false))
        }
        // Files in another order, twice, or gone.
        5 => {
            let mut all: Vec<_> = heads.windows(2).map(|w| real[w[0]..w[1]].to_vec()).collect();
            let (at, to) = (rng.below(all.len() as u64) as usize, rng.below(all.len() as u64) as usize);
            let what = rng.below(3);
            match what {
                0 => all.swap(at, to),
                1 => all.insert(at, all[to].clone()),
                _ => drop(all.remove(at)),
            }
            b.truncate(HEADER);
            b.extend(all.concat());
            put(b, 12, (all.len() as u32).to_le_bytes());
            (format!("files {at}, {to}: {what}"), Some(what != 2))
        }
        _ => {
            let end = heads[heads.iter().position(|h| *h == one).unwrap() + 1];
            (format!("bytes at {}", scar(b, (name.end, end), rng)), None)
        }
    }
}

/// What a new standby gets.
#[test]
fn seed_files() {
    let (s, _, real) = source("seed-from");
    let (uuid, authority) = id_of(&s);
    assert_eq!(authority, ID);
    let want = read(&s.end());
    assert_eq!(want.len(), 20);
    each(
        |w| {
            let dir = scratch("seeded", w);
            let l = TcpListener::bind("127.0.0.1:0").unwrap();
            let from = Some(l.local_addr().unwrap().to_string());
            let (to, all) = sync_channel(4);
            let asks = request(uuid, authority);
            thread::spawn(move || give(l, all, asks));
            let cfg = Config { standby: true, seed_from: from, uuid: Some(uuid), ..seg(4 << 20) };
            Worker { dir, cfg, give: to }
        },
        |w, i, rng| {
            let mut b = real.clone();
            let (what, fits) = if i % 64 == 0 { (String::new(), Some(true)) } else { damage(&mut b, rng) };
            // "Not yet": it asks again, and gets it.
            let again = b.len() >= HEADER && b[..8] == real[..8] && b[8..12] == 3u32.to_le_bytes();
            let _ = fs::remove_dir_all(w.dir.path());
            w.give.send(b.clone()).unwrap();
            if again {
                w.give.send(real.clone()).unwrap();
                b.clone_from(&real);
            }
            let fits = if again { Some(true) } else { fits };
            let start = Shard::start(w.dir.path(), &leases(), &w.cfg, SHARDS, |_| {}, |_| Box::new(|| {}));
            match start {
                Ok(made) => {
                    drop(made);
                    assert!(fits != Some(false), "{what}: taken");
                    assert!(read(&w.dir) == want, "{what}: other objects");
                    let sb = read_superblock(w.dir.path()).unwrap().unwrap();
                    assert_eq!((sb.term, sb.uuid), (u64_at(&b, 48), uuid), "{what}");
                    assert_eq!(read_history(w.dir.path()).unwrap().unwrap().0, b[56..72], "{what}");
                }
                Err(e) => {
                    assert!(fits != Some(true), "{what}: {e:?}");
                    // No space, or one that no start takes.
                    let sb = read_superblock(w.dir.path());
                    assert!(matches!(sb, Ok(None)) || recover(w.dir.path()).is_err(), "{what}: {e:?}, {sb:?}");
                }
            }
        },
    );
}
