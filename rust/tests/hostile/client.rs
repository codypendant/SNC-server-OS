//! Clients' requests (include/snc/wire.h). They have no checksum, so each field has its own rule, and a small model of
//! the accounts and the sessions says what the answer is.

use std::collections::HashMap;
use std::io::Write;
use std::net::TcpStream;
use std::sync::{Arc, Mutex};

use crate::common::Rng;
use crate::common::wire::{Resp, call, frame, try_resp};
use crate::server::{SHARDS, Server, dial, until_closed};
use crate::{each, near};
use snc_core::account::*;
use snc_core::{MAX_KEY, ObjectId, Status, owner, recover};

const BATCH: usize = 128;
const MAX_FRAME: u32 = 48 + (64 << 10);
const SEQUENCED: u8 = 4;
const MUTATE: [u32; 4] = [OP_DEPOSIT, OP_WITHDRAW, OP_SET_EMAIL, OP_TRANSFER];
const REPLIES: [u32; 5] = [OP_CREDIT, OP_SETTLE, OP_FORGET, OP_QUERY, OP_BOUNCED];

/// A request, field by field.
#[derive(Clone, Debug, Default)]
struct Ask {
    kind: u8,
    flags: u8,
    op: u32,
    unused: [u32; 2],
    target: [u64; 2],
    expected: u64,
    session: Option<([u64; 2], u64)>,
    args: Vec<u8>,
}

fn id(v: [u64; 2]) -> ObjectId {
    ObjectId::from_bytes(&[v[0].to_le_bytes(), v[1].to_le_bytes()].concat())
}

fn halves(v: ObjectId) -> [u64; 2] {
    let b = v.to_bytes();
    [0, 8].map(|at| u64::from_le_bytes(b[at..at + 8].try_into().unwrap()))
}

impl Ask {
    /// All behind the header.
    fn body(&self) -> Vec<u8> {
        let of = |(s, n): ([u64; 2], u64)| [s[0], s[1], n].iter().flat_map(|v| v.to_le_bytes()).collect();
        [self.session.map_or(Vec::new(), of), self.args.clone()].concat()
    }

    fn bytes(&self, req_id: u64) -> Vec<u8> {
        let mut f = frame(self.kind, self.flags, self.op, req_id, id(self.target), self.expected, &self.body());
        f[6..8].copy_from_slice(&self.unused[0].to_le_bytes()[..2]);
        f[12..16].copy_from_slice(&self.unused[1].to_le_bytes());
        f
    }
}

#[derive(Clone, PartialEq, Debug)]
struct Object {
    version: u64,
    payload: Vec<u8>,
}

/// A session's last request and its answer.
struct Session {
    id: ObjectId,
    last: u64,
    ran: Option<(Key, ObjectId, u64)>,
}

/// What makes two requests the same.
type Key = (u8, u32, [u64; 2], u64, Vec<u8>);

/// What an answer must be.
#[derive(Debug)]
enum Want {
    Refused(Status),
    /// With this version, and for an application's refusal its code.
    App(u16),
    Done(ObjectId, u64, Option<Vec<u8>>),
    /// A new object: the payload, and the session its number is from.
    Made(Vec<u8>, Option<Key>),
    /// A session.
    Opened,
    Fine,
}

type Objects = HashMap<ObjectId, Object>;

struct Worker {
    conns: Vec<TcpStream>,
    sessions: Vec<Session>,
    all: Objects,
    /// Those that requests go to.
    mine: Vec<ObjectId>,
    waiting: Vec<(Ask, Want)>,
    /// The shard whose connection the batch takes.
    shard: u16,
    port: u16,
    ends: Arc<Mutex<Objects>>,
}

fn u64_at(b: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(b[at..at + 8].try_into().unwrap())
}

fn set(p: &mut [u8], at: usize, v: u64) {
    p[at..at + 8].copy_from_slice(&v.to_le_bytes());
}

/// What `op` makes of an account's payload, or why it does not; and the answer's body.
fn run(op: u32, p: &mut [u8], a: &[u8]) -> Result<Vec<u8>, Want> {
    let bad = Err(Want::Refused(Status::BadArgs));
    let balance = u64_at(p, 0) as i64;
    let change = |p: &mut [u8], to: i64| {
        let count = u64_at(p, 8) + 1;
        set(p, 0, to as u64);
        set(p, 8, count);
        set(p, 24, u64_at(a, 8));
        Ok(p[..16].to_vec())
    };
    match op {
        OP_GET | OP_GET_BALANCE if !a.is_empty() => bad,
        OP_GET => Ok(p.to_vec()),
        OP_GET_BALANCE => Ok(p[..16].to_vec()),
        OP_DEPOSIT | OP_WITHDRAW if a.len() != 16 || u64_at(a, 0) as i64 <= 0 => bad,
        OP_DEPOSIT => balance.checked_add(u64_at(a, 0) as i64).map_or(Err(Want::App(APP_OVERFLOW)), |to| change(p, to)),
        OP_WITHDRAW if balance < u64_at(a, 0) as i64 => Err(Want::App(APP_INSUFFICIENT_FUNDS)),
        OP_WITHDRAW => change(p, balance - u64_at(a, 0) as i64),
        OP_SET_EMAIL if a.len() != 80 || a[8] > 64 => bad,
        OP_SET_EMAIL => {
            let (n, count) = (usize::from(a[8]), u64_at(p, 8) + 1);
            p[40..104].fill(0);
            p[40..40 + n].copy_from_slice(&a[9..9 + n]);
            p[32] = a[8];
            set(p, 8, count);
            set(p, 24, u64_at(a, 0));
            Ok(Vec::new())
        }
        // Only ones that are refused are sent: what it takes changes two objects, one of them later.
        OP_TRANSFER if a.len() != 32 || u64_at(a, 16) as i64 <= 0 => bad,
        OP_TRANSFER => Err(Want::App(APP_INSUFFICIENT_FUNDS)),
        _ => unreachable!(),
    }
}

fn new_account(a: &[u8]) -> Result<Vec<u8>, Want> {
    if a.len() != CREATE_ARGS_LEN || a[16] > 64 || a[17] > 96 {
        return Err(Want::Refused(Status::BadArgs));
    }
    if (u64_at(a, 0) as i64) < 0 {
        return Err(Want::App(APP_OVERFLOW));
    }
    let (email, name) = (usize::from(a[16]), usize::from(a[17]));
    let mut p = vec![0; PAYLOAD_LEN];
    set(&mut p, 0, u64_at(a, 0));
    set(&mut p, 16, u64_at(a, 8));
    set(&mut p, 24, u64_at(a, 8));
    (p[32], p[33]) = (a[16], a[17]);
    p[40..40 + email].copy_from_slice(&a[24..24 + email]);
    p[104..104 + name].copy_from_slice(&a[88..88 + name]);
    Ok(p)
}

impl Worker {
    fn new(port: u16, ends: Arc<Mutex<Objects>>) -> Worker {
        let mut conns: Vec<_> = (0..SHARDS).map(|s| dial(port + s)).collect();
        let open = |c| Session { id: call(c, frame(7, 0, 0, 0, ObjectId::NULL, 0, &[])).id, last: 0, ran: None };
        let sessions = conns.iter_mut().map(open).collect();
        let waiting = Vec::new();
        Worker { conns, sessions, all: HashMap::new(), mine: Vec::new(), waiting, shard: 0, port, ends }
    }

    fn good(&self, rng: &mut Rng) -> Ask {
        let email = |rng: &mut Rng| {
            let n = 1 + rng.below(64);
            (n as u8, [rng.bytes(n as usize), vec![0; 64 - n as usize]].concat())
        };
        let mut a = Ask { flags: rng.below(4) as u8, ..Ask::default() };
        let some = self.mine.get(rng.below(8) as usize).copied();
        let Some(some) = some.filter(|_| rng.chance(97)) else {
            let (n, e) = email(rng);
            let (now, name) = (rng.next(), rng.bytes(96));
            (a.kind, a.op) = (2, TYPE_ID);
            a.args =
                [&rng.below(100).to_le_bytes()[..], &now.to_le_bytes(), &[n, 9, 0, 0, 0, 0, 0, 0], &e, &name].concat();
            return self.number(a, rng);
        };
        (a.kind, a.target) = (1, halves(some));
        let amount = |rng: &mut Rng| [(1 + rng.below(50)).to_le_bytes(), rng.next().to_le_bytes()].concat();
        (a.op, a.args) = match rng.below(12) {
            0..4 => (OP_DEPOSIT, amount(rng)),
            4..6 => (OP_WITHDRAW, amount(rng)),
            6 => {
                let (n, e) = email(rng);
                (OP_SET_EMAIL, [&rng.next().to_le_bytes()[..], &[n], &e, &[0; 7]].concat())
            }
            7 => (OP_GET, Vec::new()),
            8 => (OP_GET_BALANCE, Vec::new()),
            9 => {
                let (_, e) = email(rng);
                a.kind = 6;
                (EMAIL_INDEX, [&(1 + rng.below(4096)).to_le_bytes()[..], &e[..rng.below(64) as usize]].concat())
            }
            10 => {
                a.kind = [3, 4, 5, 7][rng.below(40).min(3) as usize];
                a.flags = 0;
                (0, Vec::new())
            }
            _ => {
                let to = self.mine[rng.below(self.mine.len() as u64) as usize];
                (OP_TRANSFER, [&to.to_bytes()[..], &(i64::MAX as u64).to_le_bytes(), &[0; 8]].concat())
            }
        };
        self.number(a, rng)
    }

    /// Half of those that can have one get the next number of this shard's session.
    fn number(&self, mut a: Ask, rng: &mut Rng) -> Ask {
        if matches!(a.kind, 1 | 2) && rng.chance(50) {
            let s = &self.sessions[usize::from(self.shard)];
            a.flags |= SEQUENCED;
            a.session = Some((halves(s.id), s.last + 1));
        }
        a
    }

    /// Changes one field.
    fn damage(&self, a: &mut Ask, rng: &mut Rng) {
        let other = |rng: &mut Rng| match rng.below(8) {
            0 => [0, 0],
            1 => [rng.next(), rng.next()],
            2 => [halves(self.sessions[0].id)[0], rng.next()],
            3 => halves(self.sessions[rng.below(SHARDS.into()) as usize].id),
            _ => self.mine.get(rng.below(8) as usize).map_or([1, 1], |i| halves(*i)),
        };
        match rng.below(14) {
            0 => a.kind = rng.below(20) as u8 * if rng.chance(20) { 13 } else { 1 },
            1 => a.flags = rng.next() as u8,
            2 => a.flags ^= SEQUENCED,
            3 | 4 => {
                a.op = [TYPE_ID, 1, 0, u32::MAX, EMAIL_INDEX, OP_CREATE + rng.below(15) as u32, rng.next() as u32]
                    [rng.below(7) as usize]
            }
            5 => a.op = a.op.wrapping_add(rng.below(5) as u32).wrapping_sub(2),
            6 => a.unused = [rng.next() as u32, rng.next() as u32],
            7 => a.target = other(rng),
            8 => {
                let version = self.all.get(&id(a.target)).map_or(3, |o| o.version);
                a.expected = if rng.chance(40) { version } else { near(version, rng) };
            }
            9 if a.session.is_some() => a.session.as_mut().unwrap().0 = other(rng),
            9 | 10 if a.session.is_some() => a.session.as_mut().unwrap().1 = near(a.session.unwrap().1, rng),
            11 => {
                let n = [a.args.len() as u64 + rng.below(9), rng.below(a.args.len() as u64 + 1), rng.below(1 << 16)]
                    [rng.below(9).min(2) as usize];
                let n = n.min((64 << 10) - 24) as usize;
                let fill = rng.next() as u8;
                a.args.resize(n, fill);
            }
            // A transfer begins with an ID, and one like it may be somebody's.
            12 if a.args.len() >= 24 => {
                let at = [16, 17, 18, 19, 0, 8][rng.below(if a.op == OP_TRANSFER { 4 } else { 6 }) as usize];
                a.args[at] = rng.next() as u8;
            }
            _ if a.args.len() >= 8 && a.op != OP_TRANSFER => {
                let v = near(u64_at(&a.args, 0), rng);
                set(&mut a.args, 0, v);
            }
            _ => a.args = rng.bytes(16),
        }
    }

    /// It would move money, and so change a second object at some later time.
    fn moves(&self, a: &Ask) -> bool {
        let body = a.body();
        let args = &body[if a.flags & SEQUENCED != 0 { body.len().min(24) } else { 0 }..];
        let has = self.all.get(&id(a.target)).map_or(0, |o| u64_at(&o.payload, 0) as i64);
        a.kind == 1 && a.op == OP_TRANSFER && args.len() == 32 && (1..=has).contains(&(u64_at(args, 16) as i64))
    }

    /// The answer, and what it changes here.
    fn model(&mut self, a: &Ask) -> Want {
        let refused = Want::Refused;
        let (body, target) = (a.body(), id(a.target));
        match a.kind {
            4 | 5 => return Want::Fine,
            6 => {
                let formed = a.flags & SEQUENCED == 0 && body.len() >= 8 && (1..=4096).contains(&(u64_at(&body, 0)));
                let whole = formed && body.len() - 8 <= MAX_KEY && a.op == EMAIL_INDEX;
                return if whole { Want::Fine } else { refused(Status::BadArgs) };
            }
            7 => return if a.flags == 0 && body.is_empty() { Want::Opened } else { refused(Status::BadArgs) },
            _ => {}
        }
        let (mut seq, mut args) = (None, &body[..]);
        if a.flags & SEQUENCED != 0 {
            if body.len() < 24 || body[..16] == [0; 16] {
                return refused(Status::BadArgs);
            }
            seq = Some((ObjectId::from_bytes(&body[..16]), u64_at(&body, 16)));
            args = &body[24..];
        }
        if !(1..=3).contains(&a.kind) {
            return refused(Status::BadArgs);
        }
        let here = owner(target, SHARDS) == self.shard;
        if seq.is_some() && a.kind != 3 && !here && !(a.kind == 2 && target.is_null()) {
            return refused(Status::NotOwner);
        }
        let key: Key = (a.kind, a.op, a.target, a.expected, args.to_vec());
        let numbered =
            seq.filter(|_| a.kind == 2 || (a.kind == 1 && (MUTATE.contains(&a.op) || REPLIES.contains(&a.op))));
        if let Some((session, n)) = numbered {
            let s = &self.sessions[usize::from(self.shard)];
            if n == 0 {
                return refused(Status::BadArgs);
            }
            if session != s.id {
                return refused(Status::SessionExpired);
            }
            if n < s.last {
                return refused(Status::ReplayedOld);
            }
            if n == s.last {
                return match &s.ran {
                    Some((ran, id, version)) if *ran == key => Want::Done(*id, *version, None),
                    _ => refused(Status::BadArgs),
                };
            }
        }
        let bad_type = self.sessions.iter().any(|s| s.id == target);
        if a.kind == 2 {
            return match a.op {
                1 | 2 => refused(if args.is_empty() { Status::UnknownOp } else { Status::BadArgs }),
                TYPE_ID => match new_account(args) {
                    Ok(p) => {
                        if let Some((_, n)) = numbered {
                            let s = &mut self.sessions[usize::from(self.shard)];
                            (s.last, s.ran) = (n, None);
                        }
                        Want::Made(p, numbered.map(|_| key))
                    }
                    Err(why) => why,
                },
                _ => refused(Status::TypeMismatch),
            };
        }
        let known = MUTATE.contains(&a.op) || REPLIES.contains(&a.op) || [OP_GET, OP_GET_BALANCE].contains(&a.op);
        if bad_type {
            return refused(if a.kind == 1 && known { Status::TypeMismatch } else { Status::UnknownOp });
        }
        let Some(o) = self.all.get_mut(&target) else { return refused(Status::NotFound) };
        if a.kind == 1 && !known {
            return refused(Status::UnknownOp);
        }
        let most = [(OP_DEPOSIT, 16), (OP_WITHDRAW, 16), (OP_SET_EMAIL, 80), (OP_TRANSFER, 32)];
        let most = most.iter().find(|m| m.0 == a.op).map_or(0, |m| m.1);
        if a.kind == 1 && (args.len() > most || REPLIES.contains(&a.op)) {
            return refused(Status::BadArgs);
        }
        if a.expected != 0 && a.expected != o.version {
            return refused(Status::VersionConflict);
        }
        if a.kind == 3 {
            if u64_at(&o.payload, 0) != 0 {
                return Want::App(APP_NOT_EMPTY);
            }
            let version = o.version + 1;
            self.all.remove(&target);
            self.mine.retain(|m| *m != target);
            return Want::Done(target, version, None);
        }
        if a.op == OP_TRANSFER && args.len() >= 16 && args[..16] == target.to_bytes() {
            return refused(Status::BadArgs);
        }
        match run(a.op, &mut o.payload, args) {
            Ok(said) => {
                o.version += u64::from(MUTATE.contains(&a.op));
                if let Some((_, n)) = numbered {
                    let s = &mut self.sessions[usize::from(self.shard)];
                    (s.last, s.ran) = (n, Some((key, target, o.version)));
                }
                Want::Done(target, o.version, Some(said))
            }
            Err(why) => why,
        }
    }

    /// Sends what waits, and compares every answer; then every object that the requests went to.
    fn flush(&mut self, rng: &mut Rng) {
        let waiting = std::mem::take(&mut self.waiting);
        let c = &mut self.conns[usize::from(self.shard)];
        let high = rng.next() << 8;
        let sent: Vec<u8> = waiting.iter().enumerate().flat_map(|(i, (a, _))| a.bytes(high | i as u64)).collect();
        c.write_all(&sent).unwrap();
        let mut all: Vec<Option<Resp>> = (0..waiting.len()).map(|_| None).collect();
        for _ in &waiting {
            let r = try_resp(c).unwrap_or_else(|e| panic!("{e}, after {waiting:?}"));
            assert_eq!(r.req_id & !0xff, high);
            let at = (r.req_id & 0xff) as usize;
            assert!(all[at].replace(r).is_none(), "two answers to one request");
        }
        let status = |r: &Resp, s: Status| r.status == s as u16;
        for ((a, want), r) in waiting.iter().zip(all.into_iter().flatten()) {
            let right = match want {
                Want::Refused(s) => status(&r, *s) && r.body.is_empty(),
                Want::App(code) => status(&r, Status::App) && r.app_code == *code,
                Want::Done(id, version, body) => {
                    status(&r, Status::Ok) && r.id == *id && r.version == *version && body.iter().all(|b| *b == r.body)
                }
                Want::Made(..) => status(&r, Status::Ok) && r.version == 1 && !self.all.contains_key(&r.id),
                Want::Opened => status(&r, Status::Ok) && !r.id.is_null(),
                Want::Fine => status(&r, Status::Ok),
            };
            assert!(right, "{a:?} to shard {}: {r:?}, not {want:?}", self.shard);
            if let Want::Made(payload, key) = want {
                let s = &mut self.sessions[usize::from(self.shard)];
                if let Some(key) = key.clone().filter(|_| s.ran.is_none()) {
                    s.ran = Some((key, r.id, 1));
                }
                self.all.insert(r.id, Object { version: 1, payload: payload.clone() });
                if self.mine.len() < 8 { self.mine.push(r.id) } else { self.mine[rng.below(8) as usize] = r.id }
            }
        }
        for m in &self.mine {
            let r = call(&mut self.conns[usize::from(self.shard)], frame(1, 0, OP_GET, 0, *m, 0, &[]));
            assert_eq!(Object { version: r.version, payload: r.body }, self.all[m], "{m}, after {waiting:?}");
        }
        self.shard = rng.below(SHARDS.into()) as u16;
    }

    /// A frame that is none, on a connection of its own, and what comes back before the end.
    fn broken(&self, rng: &mut Rng) {
        let port = self.port + self.shard;
        let target = self.mine.first().map_or([1, 1], |m| halves(*m));
        let args = amount_args(1, 1).to_vec();
        let whole = Ask { kind: 1, op: OP_DEPOSIT, target, args, ..Ask::default() }.bytes(7);
        let mut f = whole.clone();
        let (what, close) = match rng.below(6) {
            0 => {
                let n = [rng.below(48) as u32, MAX_FRAME + 1 + rng.below(99) as u32, rng.next() as u32 | 1 << 31];
                f[..4].copy_from_slice(&n[rng.below(3) as usize].to_le_bytes());
                ("a length that no frame has", false)
            }
            1 => {
                f.truncate(rng.below(f.len() as u64) as usize);
                ("cut short", true)
            }
            2 => {
                let n = (f.len() as u32 + 1 + rng.below(60_000) as u32).min(MAX_FRAME);
                f[..4].copy_from_slice(&n.to_le_bytes());
                ("longer than what comes", true)
            }
            3 => {
                f[..4].copy_from_slice(&(48 + rng.below(8) as u32).to_le_bytes());
                ("shorter than it is", true) // the rest is the length of a frame that there is not
            }
            4 => {
                f = (0..1 + rng.below(300)).map(|_| rng.next() as u8).collect();
                if f.len() >= 4 {
                    f[3] |= 0x80;
                }
                ("any bytes", true)
            }
            _ => {
                // In two parts it is a frame like any other. This one is a read.
                let get = Ask { kind: 1, op: OP_GET, target, ..Ask::default() }.bytes(7);
                let (a, b) = get.split_at(rng.below(get.len() as u64) as usize);
                let said = until_closed(port, &[a, b], true);
                let want = self.all.get(&id(target));
                assert_eq!(said.len(), 48 + want.map_or(0, |o| o.payload.len()));
                assert!(want.is_none_or(|o| said[48..] == o.payload));
                return;
            }
        };
        let said = until_closed(port, &[&f], close);
        // One that is shorter than it is runs, and is refused, before what follows ends the connection.
        let refused = what.starts_with("shorter") && said.len() == 48 && said[6] == Status::BadArgs as u8;
        assert!(said.is_empty() || refused, "{what}, {f:?}: {said:?}");
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.flush(&mut Rng(0));
        self.ends.lock().unwrap().extend(self.all.drain());
    }
}

#[test]
fn client() {
    let s = Server::start("client", &["--checkpoint-s", "2"]);
    let ends = Arc::new(Mutex::new(Objects::new()));
    each(
        |_| Worker::new(s.port, ends.clone()),
        |w, i, rng| {
            if rng.chance(5) {
                w.flush(rng);
                return w.broken(rng);
            }
            let mut a = w.good(rng);
            for _ in 0..[0, 1, 1, 1, 2][rng.below(5) as usize] {
                w.damage(&mut a, rng);
            }
            if w.moves(&a) {
                a.op = OP_GET;
            }
            let want = w.model(&a);
            let wait = matches!(want, Want::Made(..));
            w.waiting.push((a, want));
            // What a create is called is known only once it is answered.
            if wait || w.waiting.len() == BATCH || i % 8192 < 8 {
                w.flush(rng);
            }
        },
    );
    let dir = s.end();
    let found = recover(dir.path()).unwrap().0;
    for (id, o) in ends.lock().unwrap().iter() {
        let now = found.get(id).map(|o| Object { version: o.version, payload: o.payload.clone() });
        assert_eq!(now.as_ref(), Some(o), "{id}");
    }
}
