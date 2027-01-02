//! Follow-ups that another group's shard sends a server of a cluster. A small model of docs/TRANSFERS.md says what each
//! does to the accounts here and what comes back; every one that is counted ends once.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::Instant;

use crate::common::Rng;
use crate::common::wire::{call, frame};
use crate::log::u64_at;
use crate::plane::{Plane, map};
use crate::server::{SHARDS, Server, dial, until_closed};
use crate::{LIMIT, each, near, put, scar};
use snc_core::account::*;
use snc_core::testdir::free_ports;
use snc_core::{ObjectId, SLOTS, Status, owner};

const FRAME: usize = 64;
const EPOCH: u32 = 5;
const RUN: u64 = 7;
/// Follow-ups that one shard keeps for a newer map, before it reads no more of them: 1024.
const KEPT: u64 = 900;
const ACCOUNTS: usize = 6;
/// A destination's answers.
const REFUSED: u64 = 0;
const CREDITED: u64 = 1;
const RETRY: u64 = 2;

#[derive(Debug)]
struct Account {
    balance: i64,
    /// Changes of the balance.
    changes: u64,
    /// Of each credit that its sender may ask about, the sender, its number and whether it was taken.
    taken: Vec<([u8; 16], u64, bool)>,
}

/// Each way between this end and one shard there.
struct Link {
    /// This end's: what is sent.
    to: TcpStream,
    from: TcpStream,
    /// Its name for the connection it made.
    conn: u64,
    run: u64,
    accounts: BTreeMap<[u8; 16], Account>,
    kept: u64,
}

struct Worker {
    tag: String,
    /// The server, its stand-in control plane, and where this end listens.
    there: Option<(Server, Plane, TcpListener)>,
    links: Vec<Link>,
    turn: u64,
}

/// An ID whose slot is in that group and, there, that shard's.
fn any(group: usize, shard: u16, rng: &mut Rng) -> ObjectId {
    let here = |id: &ObjectId| usize::from(id.slot()) * 2 / SLOTS == group && owner(*id, SHARDS) == shard;
    (0..).map(|_| ObjectId::new(rng.next() >> 20, 1 + rng.below(1 << 30))).find(here).unwrap()
}

fn beat(l: &Link) -> [u8; FRAME] {
    let mut f = [0; FRAME];
    put(&mut f, 0, l.conn.to_le_bytes());
    f[41] = 3;
    f
}

fn read<const N: usize>(s: &mut TcpStream) -> [u8; N] {
    let mut b = [0; N];
    s.read_exact(&mut b).unwrap();
    b
}

impl Worker {
    fn start(&mut self) {
        self.check();
        if let Some((s, ..)) = self.there.take() {
            self.links.clear();
            drop(s.end());
        }
        let ports = [free_ports(SHARDS), free_ports(SHARDS)];
        let l = TcpListener::bind(("127.0.0.1", ports[1])).unwrap();
        let plane = Plane::new(map(EPOCH.into(), ports));
        // This end says something only with each batch.
        let times = ["--xnode-dead-ms", "20000", "--xnode-release-ms", "30000", "--xnode-block-ms", "20000"];
        let s = Server::in_cluster(&self.tag, &plane, &times);
        let mut made: Vec<_> = (0..SHARDS)
            .map(|_| {
                let (mut from, _) = l.accept().unwrap();
                from.set_read_timeout(Some(LIMIT)).unwrap();
                let h = read::<48>(&mut from);
                (h, from)
            })
            .collect();
        made.sort_by_key(|(h, _)| h[6]);
        for (shard, (h, mut from)) in (0..).zip(made) {
            assert!(h[..4] == *b"SCN2" && h[6] == shard as u8, "{h:x?}");
            let (conn, run) = (u64_at(&h, 24), u64_at(&h, 32));
            let mut answer = [0; 32];
            answer[..4].copy_from_slice(b"SNCA");
            put(&mut answer, 8, conn.to_le_bytes());
            put(&mut answer, 16, RUN.to_le_bytes());
            from.write_all(&answer).unwrap();
            let mut hello = h;
            put(&mut hello, 4, [1, 0, 0, 0]);
            put(&mut hello, 24, 0xabcdu64.to_le_bytes());
            put(&mut hello, 32, RUN.to_le_bytes());
            let mut to = dial(ports[0] + shard);
            to.write_all(&hello).unwrap();
            let a = read::<32>(&mut to);
            assert!(a[..4] == *b"SNCA" && u64_at(&a, 8) == 0xabcd && u64_at(&a, 16) == run, "{a:x?}");
            let mut sync = [0; FRAME];
            put(&mut sync, 0, conn.to_le_bytes());
            put(&mut sync, 24, run.to_le_bytes());
            sync[32..36].copy_from_slice(&h[44..48]);
            sync[41] = 2;
            to.write_all(&sync).unwrap();
            while read::<FRAME>(&mut from)[41] != 2 {}
            self.links.push(Link { to, from, conn, run, accounts: BTreeMap::new(), kept: 0 });
        }
        let mut c = dial(s.port);
        while self.links.iter().any(|l| l.accounts.len() < ACCOUNTS) {
            let full = self.links.iter().all(|l| l.accounts.is_empty());
            let balance = if full { i64::MAX - 1_000_000 } else { 5 };
            let r = call(&mut c, frame(2, 0, TYPE_ID, 0, ObjectId::NULL, 0, &create_args(balance, 1, b"a@b", b"n")));
            assert_eq!(r.status, Status::Ok as u16);
            let all = &mut self.links[usize::from(owner(r.id, SHARDS))].accounts;
            all.insert(r.id.to_bytes(), Account { balance, changes: 0, taken: Vec::new() });
            if r.id.slot().is_multiple_of(7) {
                c = dial(s.port + 1 - (c.peer_addr().unwrap().port() - s.port));
            }
        }
        self.there = Some((s, plane, l));
    }

    /// An account that is not as the model has it.
    fn wrong(&self) -> Option<String> {
        let mut c = dial(self.there.as_ref()?.0.port);
        self.links.iter().flat_map(|l| &l.accounts).find_map(|(id, a)| {
            let p = call(&mut c, frame(1, 0, OP_GET, 0, ObjectId::from_bytes(id), 0, &[])).body;
            let now = (u64_at(&p, 0) as i64, u64_at(&p, 8), usize::from(u16::from_le_bytes([p[38], p[39]])));
            (now != (a.balance, a.changes, a.taken.len())).then(|| format!("{now:?}, not {a:?}"))
        })
    }

    fn check(&self) {
        assert_eq!(self.wrong(), None);
    }
}

/// A follow-up as its sender would send it.
fn good(l: &Link, shard: u16, rng: &mut Rng) -> [u8; FRAME] {
    let known = l.accounts.iter().nth(rng.below(ACCOUNTS as u64) as usize).unwrap();
    let (mut source, mut target) = (any(1, 0, rng).to_bytes(), *known.0);
    let (mut seq, mut op, mut fail, mut len, mut second) =
        (rng.below(1 << 40), OP_CREDIT, OP_BOUNCED, 16, rng.below(1000) as i64);
    let old = (!known.1.taken.is_empty()).then(|| known.1.taken[rng.below(known.1.taken.len() as u64) as usize]);
    match rng.below(10) {
        0..4 if old.is_some() => {
            (source, seq) = (old.unwrap().0, old.unwrap().1);
            (op, fail, len, second) = (OP_FORGET, 0, 8, 0);
        }
        4 if old.is_some() => (source, seq) = (old.unwrap().0, old.unwrap().1),
        5 => (op, fail, len, second) = (OP_QUERY, OP_FORGET, 8, 0),
        6 => (op, fail, second) = (OP_SETTLE, 0, rng.below(5) as i64),
        7 => (op, fail) = (OP_BOUNCED, 0),
        8 => target = any(0, shard, rng).to_bytes(),
        _ => {}
    }
    let mut f = [0; FRAME];
    for (at, id) in [(0, source), (16, target)] {
        let id = ObjectId::from_bytes(&id);
        put(&mut f, at, id.hi.to_le_bytes());
        put(&mut f, at + 8, id.lo.to_le_bytes());
    }
    put(&mut f, 32, op.to_le_bytes());
    put(&mut f, 36, fail.to_le_bytes());
    (f[40], f[42]) = (len, 1);
    put(&mut f, 44, EPOCH.to_le_bytes());
    put(&mut f, 48, seq.to_le_bytes());
    put(&mut f, 56, second.to_le_bytes());
    f
}

fn damage(f: &mut [u8; FRAME], rng: &mut Rng) {
    const FIELDS: [(usize, usize); 12] =
        [(0, 8), (8, 8), (16, 8), (24, 8), (32, 4), (36, 4), (40, 1), (41, 1), (42, 1), (44, 4), (48, 8), (56, 8)];
    if rng.chance(20) {
        scar(f, (0, FRAME), rng);
        return;
    }
    let (at, n) = FIELDS[rng.below(12) as usize];
    let mut v = [0; 8];
    v[..n].copy_from_slice(&f[at..at + n]);
    let v = match at {
        32 | 36 if rng.chance(50) => 999 + rng.below(18),
        _ => near(u64::from_le_bytes(v), rng),
    };
    f[at..at + n].copy_from_slice(&v.to_le_bytes()[..n]);
}

fn id(f: &[u8], at: usize) -> ObjectId {
    ObjectId { hi: u64_at(f, at), lo: u64_at(f, at + 8) }
}

/// What a frame does.
#[derive(Debug, PartialEq)]
enum Does {
    /// That comes back; it is how the exchange ends.
    Answers(Vec<u8>),
    /// It ends and nothing comes back.
    Ends,
    /// It counts nowhere.
    Nothing,
    /// It waits for a newer map.
    Waits,
    /// It says something of the link itself, or speaks for an account here.
    Skip,
}

fn model(links: &mut [Link], shard: u16, f: &[u8; FRAME]) -> Does {
    let num = |at: usize| u32::from_le_bytes(f[at..at + 4].try_into().unwrap());
    match f[41] {
        0 => {}
        1 | 2 if u64_at(f, 24) != links[usize::from(shard)].run => return Does::Nothing,
        4.. => return Does::Nothing,
        _ => return Does::Skip,
    }
    let (source, target) = (id(f, 0), id(f, 16));
    if links.iter().any(|l| l.accounts.contains_key(&source.to_bytes())) {
        return Does::Skip;
    }
    // One that comes back from there, and nobody here had sent any.
    if f[42] & 2 != 0 {
        return Does::Nothing;
    }
    let counted = f[42] & 1 != 0;
    let over = if counted { Does::Ends } else { Does::Nothing };
    let here = |id: ObjectId| usize::from(id.slot()) < SLOTS / 2;
    if num(44) > EPOCH {
        return Does::Waits;
    }
    if num(44) < EPOCH || !here(target) {
        return over;
    }
    // One that nobody counts goes on to the shard that has its target, as it does where the links count nothing.
    let at = owner(target, SHARDS);
    if at != shard && counted {
        return over;
    }
    let len = f[40].min(16);
    let mut args = [0; 16];
    args[..len.into()].copy_from_slice(&f[48..48 + usize::from(len)]);
    let (seq, second) = (u64_at(&args, 0), u64_at(&args, 8));
    let about = |op: u32, fail: u32, len: u8, args: [u64; 2]| {
        if !counted || here(source) || owner(source, SHARDS) != 0 {
            return if counted { Does::Ends } else { Does::Nothing };
        }
        let mut b = [&f[16..32], &f[..16], &op.to_le_bytes(), &fail.to_le_bytes(), &[len, 0, 2, 0]].concat();
        b.extend([&EPOCH.to_le_bytes()[..], &args[0].to_le_bytes(), &args[1].to_le_bytes()].concat());
        Does::Answers(b)
    };
    let op = num(32);
    let runs = [OP_DEPOSIT, OP_WITHDRAW, OP_SET_EMAIL, OP_GET, OP_GET_BALANCE, OP_TRANSFER].contains(&op);
    let follows = (OP_CREDIT..=OP_BOUNCED).contains(&op);
    let Some(a) = links[usize::from(at)].accounts.get_mut(&target.to_bytes()).filter(|_| runs || follows) else {
        return if num(36) == 0 { over } else { about(num(36), 0, len, [seq, second]) };
    };
    if runs || source.is_null() || len != if matches!(op, OP_FORGET | OP_QUERY) { 8 } else { 16 } {
        return over;
    }
    let from = source.to_bytes();
    let old = a.taken.iter().position(|t| (t.0, t.1) == (from, seq));
    match op {
        OP_CREDIT => {
            let code = match old {
                Some(at) => a.taken[at].2,
                None if a.taken.len() == MAX_ENTRIES => return about(OP_SETTLE, 0, 16, [seq, RETRY]),
                None => {
                    let sum = a.balance.checked_add(second as i64).filter(|_| second as i64 > 0);
                    a.taken.push((from, seq, sum.is_some()));
                    a.changes += u64::from(sum.is_some());
                    a.balance = sum.unwrap_or(a.balance);
                    sum.is_some()
                }
            };
            about(OP_SETTLE, 0, 16, [seq, if code { CREDITED } else { REFUSED }])
        }
        // Nothing was sent from here, so there is nothing to settle.
        OP_SETTLE if second != RETRY => about(OP_FORGET, 0, 8, [seq, 0]),
        OP_QUERY => about(OP_FORGET, 0, 8, [seq, 0]),
        OP_FORGET => {
            old.map(|at| a.taken.remove(at));
            over
        }
        _ => over,
    }
}

impl Worker {
    fn batch(&mut self, rng: &mut Rng) {
        let shard = rng.below(SHARDS.into()) as u16;
        let l = &self.links[usize::from(shard)];
        let (mut b, mut answers, mut counted, mut all) = (beat(l).to_vec(), BTreeMap::new(), 0u64, Vec::new());
        let mut strays = false;
        for _ in 0..1 + rng.below(32) {
            let f = loop {
                let mut f = good(&self.links[usize::from(shard)], shard, rng);
                (0..[0, 1, 1, 2][rng.below(4) as usize]).for_each(|_| damage(&mut f, rng));
                let newer = u32::from_le_bytes(f[44..48].try_into().unwrap()) > EPOCH;
                if newer && !rng.chance(2) {
                    continue;
                }
                match model(&mut self.links, shard, &f) {
                    Does::Skip => continue,
                    Does::Answers(a) => {
                        *answers.entry(a).or_insert(0u64) += 1;
                        counted += 1;
                    }
                    Does::Ends => counted += 1,
                    Does::Waits => self.links[usize::from(shard)].kept += 1,
                    Does::Nothing => {}
                }
                strays |= f[42] & 1 == 0 && owner(id(&f, 16), SHARDS) != shard;
                break f;
            };
            all.push(f);
            b.extend(f);
        }
        // Behind all of them one that is answered, so that what it is answered after has happened.
        let mut last = [0; FRAME];
        while !(last[41] == 0 && last[32..36] == OP_QUERY.to_le_bytes()) {
            last = good(&self.links[usize::from(shard)], shard, rng);
        }
        let Does::Answers(a) = model(&mut self.links, shard, &last) else { panic!("{last:x?}") };
        *answers.entry(a).or_insert(0) += 1;
        counted += 1;
        b.extend(last);
        let l = &mut self.links[usize::from(shard)];
        l.to.write_all(&b).unwrap();
        let mut came = Vec::new();
        while counted > 0 {
            let mut f = [0; FRAME];
            if let Err(e) = l.from.read_exact(&mut f) {
                panic!("{e}: {counted} did not end of {all:x?}, {came:x?}");
            }
            came.push(f);
            match f[41] {
                0 => {
                    let n = answers.get_mut(&f[..]).filter(|n| **n > 0);
                    *n.unwrap_or_else(|| panic!("{f:x?} to {all:x?}")) -= 1;
                    counted -= 1;
                }
                1 => {
                    assert_eq!(u64_at(&f, 24), RUN);
                    let n = u64_at(&f, 0);
                    assert!(n <= counted, "{n} ended, not {counted}, of {all:x?}");
                    counted -= n;
                }
                _ => assert!(f[41] == 3, "{f:x?}"),
            }
        }
        assert!(answers.values().all(|n| *n == 0), "{answers:x?} did not come of {all:x?}");
        if strays {
            let by = Instant::now() + LIMIT;
            while self.wrong().is_some() && Instant::now() < by {}
        }
    }

    /// A connection that is none of a node: the links there are live on.
    fn stranger(&self, rng: &mut Rng) {
        let port = self.links[0].to.peer_addr().unwrap().port() + rng.below(SHARDS.into()) as u16;
        let mut b = vec![0; rng.below(200) as usize];
        b.iter_mut().for_each(|b| *b = rng.next() as u8);
        assert_eq!(until_closed(port, &[&b], true), [], "{b:x?}");
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            self.check();
            drop(self.there.take().unwrap().0.end());
        }
    }
}

/// An input is a batch of 1 to 32 follow-ups.
#[test]
fn exchange() {
    each(
        |w| {
            let mut w = Worker { tag: format!("exchange-{w}"), there: None, links: Vec::new(), turn: 0 };
            w.start();
            w
        },
        |w, _, rng| {
            w.turn += 1;
            if w.turn % 50_000 == 0 || w.links.iter().any(|l| l.kept > KEPT) {
                w.start();
            }
            if w.turn % 500 == 0 {
                w.check();
            }
            if rng.chance(2) { w.stranger(rng) } else { w.batch(rng) }
        },
    );
}
