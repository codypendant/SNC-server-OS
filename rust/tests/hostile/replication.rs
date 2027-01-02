//! The stream that a standby takes from its primary. A small model of docs/REPLICATION.md says what it installs of each
//! input, whether the link lives on, and how it answers each Hello.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::time::Instant;

use crate::common::wire::ask;
use crate::common::{Rng, account_records, crc32c};
use crate::log::{State, apply, seal, u64_at};
use crate::server::{SHARDS, Server, dial};
use crate::{LIMIT, each, near, put, scar};
use snc_core::wal::RECORD_HEADER;
use snc_core::{ObjectId, owner, recover};

const HELLO: usize = 64;
const HEADER: usize = 24;
const MAGIC: &[u8] = b"SNCREPL6";
/// Inputs that one standby takes: each leaves a block of its log.
const TURN: u64 = 25_000;

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

/// What a real primary says first, for shard 0.
fn hello() -> Vec<u8> {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let to = l.local_addr().unwrap().to_string();
    let _primary = Server::start("primary", &["--replica-of", &to, "--replica-timeout-ms", "0"]);
    let mut b = vec![0; HELLO];
    l.accept().unwrap().0.read_exact(&mut b).unwrap();
    assert!(b[..8] == *MAGIC && b[24..28] == [0, 0, SHARDS as u8, 0]);
    b
}

/// One shard's stream: what it holds, and the link to it.
#[derive(Default)]
struct Stream {
    next: u64,
    crc: u32,
    state: State,
    /// Whether its primary has surely named it ready, and whether it may have: that holds if the log had got as far as the
    /// frame says by then.
    proven: (bool, bool),
    link: Option<TcpStream>,
}

/// What becomes of some bytes.
#[derive(Debug, PartialEq, Clone, Copy)]
enum End {
    /// All of it is taken.
    Alive,
    /// More must come.
    Waits,
    Dropped,
    /// The checksum is right and the object is not one: it ends rather than hold it.
    Aborts,
    /// A type that the server itself writes, with its own rules.
    Skip,
}

/// Takes what a standby must take of `b` into `s`.
fn take(s: &mut Stream, shard: u16, term: u64, mut b: &[u8]) -> End {
    let known = s.next;
    while !b.is_empty() {
        if b.len() < HEADER {
            return End::Waits;
        }
        let (len, kind) = (u32_at(b, 0) as usize, u32_at(b, 4));
        let h = &b[..HEADER];
        b = &b[HEADER..];
        if kind > 3 || kind != 0 && len != 0 {
            return End::Dropped;
        }
        if kind == 3 && u64_at(h, 16) == term {
            s.proven = (s.proven.0 || u64_at(h, 8) < known, s.proven.1 || u64_at(h, 8) < s.next);
        }
        let mut left = len;
        while left > 0 {
            let (mut at, mut group) = (0, Vec::new());
            loop {
                if left - at < RECORD_HEADER || group.len() == 4 {
                    return End::Dropped;
                }
                let Some(h) = b.get(at..at + RECORD_HEADER) else { return End::Waits };
                let (size, payload) = (u32_at(h, 4) as usize, u32_at(h, 52) as usize);
                if payload > 1 << 20 || size != (RECORD_HEADER + payload).next_multiple_of(8) || size > left - at {
                    return End::Dropped;
                }
                group.push(at..at + size);
                at += size;
                if h[18] & 1 == 0 {
                    break;
                }
            }
            if at > b.len() {
                return End::Waits;
            }
            for (i, r) in group.iter().enumerate() {
                let r = &b[r.clone()];
                let sound = crc32c(&r[4..]) == u32_at(r, 0)
                    && u64_at(r, 8) == s.next + i as u64
                    && matches!(r[16..20], [1..=3, 0, 0..=1, 0])
                    && owner(ObjectId::from_bytes(&r[24..40]), SHARDS) == shard;
                if !sound {
                    return End::Dropped;
                }
                if r[16] != 3 && matches!(u32_at(r, 20), 1 | 2) {
                    return End::Skip;
                }
                if !apply(&mut State::new(), r) {
                    return End::Aborts;
                }
            }
            for r in group {
                let r = &b[r];
                apply(&mut s.state, r);
                (s.next, s.crc) = (s.next + 1, u32_at(r, 0));
            }
            (b, left) = (&b[at..], left - at);
        }
    }
    End::Alive
}

/// The status of its answer to a Hello. None: it says nothing.
fn judge(b: &[u8], real: &[u8]) -> Option<u32> {
    if b.len() >= 8 && b[..8] != *MAGIC {
        return Some(1);
    }
    if b.len() < HELLO {
        return None;
    }
    let other = |from: usize, to: usize| b[from..to] != real[from..to];
    let (term, here) = (u64_at(b, 32), u64_at(real, 32));
    Some(match () {
        _ if other(8, 32) => 1,
        _ if term < here => 3,
        _ if term == u64::MAX => 1,
        _ if other(56, 64) => 5,
        _ if other(40, 56) => 4,
        _ if term > here => return Some(u32::MAX),
        _ => 0,
    })
}

struct Worker<'a> {
    tag: String,
    hello: &'a [u8],
    account: &'a [u8],
    server: Option<Server>,
    streams: [Stream; SHARDS as usize],
    turn: u64,
    aborts: u64,
}

impl Worker<'_> {
    fn hello(&self, shard: u16) -> Vec<u8> {
        let mut h = self.hello.to_vec();
        put(&mut h, 24, shard.to_le_bytes());
        h
    }

    fn port(&self, shard: u16) -> u16 {
        self.server.as_ref().unwrap().port + SHARDS + 1 + shard
    }

    /// The 32 bytes of an answer to a Hello.
    fn answer(&self, shard: u16, status: u32) -> Vec<u8> {
        let s = &self.streams[usize::from(shard)];
        [MAGIC, &status.to_le_bytes(), &s.crc.to_le_bytes(), &s.next.to_le_bytes(), &self.hello[56..]].concat()
    }

    fn start(&mut self) {
        if let Some(s) = self.server.take() {
            self.streams.iter_mut().for_each(|s| s.link = None);
            let dir = s.end();
            let (found, ends, _) = recover(dir.path()).unwrap();
            let found: State = found.iter().map(|(id, o)| (id.to_bytes(), (o.version, o.payload.clone()))).collect();
            let mut want = State::new();
            for (s, end) in self.streams.iter_mut().zip(&ends) {
                assert_eq!(end.next_lsn, s.next);
                want.extend(s.state.drain());
            }
            assert!(found == want, "{} objects, not {}", found.len(), want.len());
        }
        let uuid: String = self.hello[8..24].iter().map(|b| format!("{b:02x}")).collect();
        self.server = Some(Server::standby(&self.tag, &uuid));
        self.streams = std::array::from_fn(|_| Stream { next: 1, ..Stream::default() });
    }

    fn record(
        &self,
        s: &Stream,
        shard: u16,
        lsn: u64,
        more: bool,
        versions: &mut HashMap<[u8; 16], u64>,
        rng: &mut Rng,
    ) -> Vec<u8> {
        let id = (0..)
            .map(|_| ObjectId::new(1, 1 + rng.below(200)))
            .find(|id| owner(*id, SHARDS) == shard)
            .unwrap()
            .to_bytes();
        let held = s.state.get(&id).map_or(0, |o| o.0);
        let version = versions.entry(id).or_insert(held);
        *version = version.saturating_add(1);
        let gone = rng.chance(10);
        let mut b = if gone { self.account[..RECORD_HEADER].to_vec() } else { self.account.to_vec() };
        let size = b.len() as u32;
        put(&mut b, 4, size.to_le_bytes());
        put(&mut b, 8, lsn.to_le_bytes());
        b[16] = if gone { 3 } else { 1 + u8::from(held > 0) };
        b[18] = more.into();
        b[24..40].copy_from_slice(&id);
        put(&mut b, 40, version.to_le_bytes());
        if gone {
            put(&mut b, 52, [0; 4]);
        } else {
            put(&mut b, 56, rng.next().to_le_bytes());
        }
        seal(&mut b, 0);
        b
    }

    /// Some frames, and where each record of them begins.
    fn frames(&self, shard: u16, rng: &mut Rng) -> (Vec<u8>, Vec<usize>, Vec<usize>) {
        let s = &self.streams[usize::from(shard)];
        let (mut b, mut heads, mut records, mut lsn, mut versions) =
            (Vec::new(), Vec::new(), Vec::new(), s.next, HashMap::new());
        for _ in 0..1 + rng.below(3) {
            heads.push(b.len());
            let kind = if rng.chance(70) { 0 } else { 1 + rng.below(3) as u32 };
            let (at, first) = (b.len(), lsn);
            b.resize(at + HEADER, 0);
            for _ in 0..if kind == 0 { 1 + rng.below(3) } else { 0 } {
                let n = 1 + rng.below(4);
                for i in 1..=n {
                    records.push(b.len());
                    b.extend(self.record(s, shard, lsn, i < n, &mut versions, rng));
                    lsn += 1;
                }
            }
            let len = (b.len() - at - HEADER) as u32;
            let (first, last) = match kind {
                0 => (first, lsn - 1),
                1 => (0, lsn - 1),
                2 => (1, lsn - 1),
                // Seldom for this term and of what it holds: nothing after that could show a wrong one.
                _ => {
                    let (term, good) = (u64_at(self.hello, 32), rng.chance(1));
                    let other = !good && rng.chance(50);
                    (lsn - u64::from(good || other), if other { near(term, rng) } else { term })
                }
            };
            put(&mut b, at, len.to_le_bytes());
            put(&mut b, at + 4, kind.to_le_bytes());
            put(&mut b, at + 8, first.to_le_bytes());
            put(&mut b, at + 16, last.to_le_bytes());
        }
        (b, heads, records)
    }

    fn damage(&self, (b, heads, records): &mut (Vec<u8>, Vec<usize>, Vec<usize>), rng: &mut Rng) -> String {
        let one = |of: &[usize], rng: &mut Rng| of[rng.below(of.len() as u64) as usize];
        let field = |b: &mut Vec<u8>, at: usize, n: usize, rng: &mut Rng| {
            let mut v = [0; 8];
            v[..n].copy_from_slice(&b[at..at + n]);
            let v = near(u64::from_le_bytes(v), rng).to_le_bytes();
            b[at..at + n].copy_from_slice(&v[..n]);
        };
        match rng.below(10) {
            0..4 if !records.is_empty() => {
                const FIELDS: [(usize, usize); 9] =
                    [(4, 4), (8, 8), (16, 2), (18, 2), (20, 4), (24, 8), (40, 8), (48, 2), (52, 4)];
                let at = one(records, rng);
                let size = (u32_at(b, at + 4) as usize).clamp(RECORD_HEADER, b.len() - at);
                let (f, n) = match rng.below(13) {
                    k @ 0..9 => FIELDS[k as usize],
                    _ if size >= RECORD_HEADER + 48 => (RECORD_HEADER + 8 * rng.below(6) as usize, 8),
                    _ => (18, 2),
                };
                match f {
                    16 if rng.chance(50) => b[at + 16] = 1 + rng.below(7) as u8,
                    18 if rng.chance(50) => b[at + 18] ^= 1,
                    _ => field(b, at + f, n, rng),
                }
                seal(&mut b[at..at + size], 0);
                format!("field {f} of the record at {at}")
            }
            4 | 5 => {
                let at = one(heads, rng);
                let (f, n) = [(0, 4), (4, 4), (8, 8), (16, 8)][rng.below(4) as usize];
                field(b, at + f, n, rng);
                format!("field {f} of the frame at {at}")
            }
            6 => {
                let cut = rng.below(b.len() as u64) as usize;
                b.truncate(cut);
                format!("cut at {cut}")
            }
            7 => {
                let (from, to) = (one(heads, rng), rng.below(1 + b.len() as u64) as usize);
                let part = b[from..from.max(to)].to_vec();
                b.extend(part);
                format!("{from}..{to} twice")
            }
            8 => {
                let (from, to) = (rng.below(b.len() as u64) as usize, rng.below(1 + b.len() as u64) as usize);
                b.drain(from..from.max(to));
                format!("{from}..{to} gone")
            }
            _ => {
                let end = b.len();
                format!("bytes at {}", scar(b, (0, end), rng))
            }
        }
    }

    /// A Hello that is not as it should be: it is answered by the rule of what is wrong, and the link there is stays.
    fn strange(&mut self, shard: u16, rng: &mut Rng) {
        let real = self.hello(shard);
        let mut h = real.clone();
        match rng.below(4) {
            0 => drop(scar(&mut h, (0, HELLO), rng)),
            1 => h.truncate(rng.below(HELLO as u64) as usize),
            _ => {
                let (at, n) = [(0, 8), (8, 8), (16, 8), (24, 2), (26, 2), (28, 4), (32, 8), (40, 8), (48, 8), (56, 8)]
                    [rng.below(10) as usize];
                let mut v = [0; 8];
                v[..n].copy_from_slice(&h[at..at + n]);
                h[at..at + n].copy_from_slice(&near(u64::from_le_bytes(v), rng).to_le_bytes()[..n]);
            }
        }
        let want = judge(&h, &real);
        // A real one, or one of a newer primary, which has the node take its term.
        if matches!(want, Some(0 | u32::MAX)) {
            return;
        }
        let mut s = dial(self.port(shard));
        s.write_all(&h).unwrap();
        if h.len() < HELLO && !rng.chance(1) {
            s.shutdown(Shutdown::Write).unwrap(); // else it waits its second
        }
        let want = want.map_or(Vec::new(), |status| self.answer(shard, status));
        assert_eq!(hear(&mut s), want, "{h:x?}");
    }

    fn stream(&mut self, shard: u16, i: u64, rng: &mut Rng) {
        let at = usize::from(shard);
        let (mut b, what, end, after) = loop {
            let mut f = self.frames(shard, rng);
            let mut what = String::new();
            for _ in 0..[0, 0, 1, 1, 1, 2][rng.below(6) as usize] {
                if f.0.is_empty() {
                    break;
                }
                what += &self.damage(&mut f, rng);
                what += "; ";
                // Their places are not known any more.
                if f.0.len() < HEADER + RECORD_HEADER || !what.starts_with("field") {
                    break;
                }
            }
            let s = &self.streams[at];
            let mut after = Stream { next: s.next, crc: s.crc, state: s.state.clone(), proven: s.proven, link: None };
            let end = take(&mut after, shard, u64_at(self.hello, 32), &f.0);
            if end == End::Skip || end == End::Aborts && (after.next != s.next || !rng.chance(1) || !rng.chance(3)) {
                continue;
            }
            break (f.0, what, end, after);
        };
        let hello = self.hello(shard);
        let greeting = self.answer(shard, 0);
        let (old, known) = (self.streams[at].link.take(), self.streams[at].next);
        let fresh = old.is_none();
        let mut s = old.unwrap_or_else(|| dial(self.port(shard)));
        if end == End::Alive {
            b.extend([&[0; 4][..], &2u32.to_le_bytes(), &(i + 2).to_le_bytes(), &[0; 8]].concat());
        }
        let sent = if fresh { [&hello[..], &b].concat() } else { b };
        let split = if rng.chance(10) { rng.below(1 + sent.len() as u64) as usize } else { sent.len() };
        // It may be gone before all of it was sent.
        let _ = s.write_all(&sent[..split]).and_then(|()| s.write_all(&sent[split..]));
        let mut acked = 0;
        let mut one = |a: &[u8]| {
            let now = u64_at(a, 0);
            assert!(now >= acked && now < after.next, "{what}: {now} acknowledged, {known}..{} sent", after.next);
            assert!(a[8..24] == [0; 16], "{what}: it asks for reads");
            acked = now;
            (now, u64_at(a, 24))
        };
        match end {
            End::Alive => {
                let (mut pinged, mut a) = (false, [0; 32]);
                if fresh {
                    s.read_exact(&mut a).unwrap_or_else(|e| panic!("{what}: {e}, no answer to a Hello"));
                    assert_eq!(a, greeting[..], "{what}");
                    put(&mut a, 0, [0; 8]);
                }
                while !pinged || acked_less(&a, after.next) {
                    s.read_exact(&mut a).unwrap_or_else(|e| panic!("{what}: {e}"));
                    pinged |= one(&a).1 >= i + 2;
                }
            }
            _ => {
                if end == End::Waits {
                    let _ = s.shutdown(Shutdown::Write);
                }
                let mut all = hear(&mut s);
                // The link can end before its first answer is sent.
                if fresh && !all.is_empty() {
                    assert!(all.len() >= 32 && all[..32] == greeting, "{what}: {all:x?}");
                    all.drain(..32);
                }
                all.as_chunks::<32>().0.iter().for_each(|a| _ = one(a));
            }
        }
        self.streams[at] = after;
        match end {
            End::Alive => self.streams[at].link = Some(s),
            End::Aborts => {
                self.aborts += 1;
                self.server = Some(self.server.take().unwrap().again("invalid object image"));
                self.streams.iter_mut().for_each(|s| (s.link, s.proven) = (None, (false, false)));
            }
            _ => {}
        }
    }
}

/// Whether it says that both its shards were named ready.
fn proven(w: &Worker) -> bool {
    let said = ask(w.server.as_ref().unwrap().admin(), "STATUS");
    let at = said.find(" proven=").unwrap_or_else(|| panic!("{said}"));
    said[at..].starts_with(" proven=1")
}

fn acked_less(a: &[u8], next: u64) -> bool {
    u64_at(a, 0) + 1 < next
}

/// All that it says until it is gone.
fn hear(s: &mut TcpStream) -> Vec<u8> {
    let mut all = Vec::new();
    match s.read_to_end(&mut all) {
        Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset => {}
        r => drop(r.expect("the link ends")),
    }
    all
}

impl Drop for Worker<'_> {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            self.start();
            println!("{}: {} ended themselves", self.tag, self.aborts);
        }
    }
}

#[test]
fn replication() {
    let (hello, account) = (hello(), account_records(1..2, false, |_| false).remove(0));
    each(
        |w| {
            let (tag, streams) = (format!("standby-{w}"), Default::default());
            let mut w = Worker { tag, hello: &hello, account: &account, server: None, streams, turn: 0, aborts: 0 };
            w.start();
            w
        },
        |w, i, rng| {
            w.turn += 1;
            if w.turn % TURN == 0 {
                w.start();
            }
            let shard = rng.below(SHARDS.into()) as u16;
            // The first one takes its history from its first primary.
            if w.streams[0].next > 1 && rng.chance(20) {
                w.strange(shard, rng)
            } else {
                w.stream(shard, i, rng)
            }
            let (sure, may) = (w.streams.iter().all(|s| s.proven.0), w.streams.iter().all(|s| s.proven.1));
            if !may && rng.chance(2) {
                assert!(!proven(w), "{i}: not ready, and it says so");
            } else if sure && rng.chance(1) {
                let end = Instant::now() + LIMIT;
                while !proven(w) {
                    assert!(Instant::now() < end, "{i}: ready, and it does not say so");
                }
            }
        },
    );
}
