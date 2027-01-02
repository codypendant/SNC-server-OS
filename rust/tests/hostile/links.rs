//! What one shard hears from a shard of another group: a Hello, the answer to its own, and frames. Two real ends are
//! linked first; then one of them hears something else, and a small model of docs/CROSS_NODE_EXCHANGE_DESIGN.md says
//! what it makes of that.

use crate::common::Rng;
use crate::log::u64_at;
use crate::{each, near, scar};
use snc_core::cluster::{Map, parse};
use snc_core::xnode::{ANSWER, Counted, Data, Do, FRAME, HELLO, Links, Me, Now, Tag, Times};
use snc_core::{FollowUp, ObjectId};

const MS: u64 = 1_000_000;
const TIMES: Times = Times { beat: 250 * MS, dead: 1000 * MS, release: 10_000 * MS };
/// Member 1 of group 1 is the other end.
const WHO: u16 = 1;
const RUNS: [u64; 2] = [70, 50];

fn map() -> Map {
    Map::new(parse("a:1:1,b:1:2|c:1:2,d:1:1").unwrap()).unwrap()
}

/// Shard 0 of group 0, and shard 1 of group 1, as far as each hears the other.
struct Ends {
    a: Links,
    b: Links,
    /// The link from each to the other.
    links: [u32; 2],
    /// Its connection at each.
    conns: [usize; 2],
}

fn data(amount: u64) -> Data {
    let what = FollowUp { op: 1000, fail_op: 1001, len: 16, args: [amount, 7] };
    Data { source: ObjectId::new(3, 4), target: ObjectId::new(5, 6), what, epoch: 9 }
}

impl Ends {
    /// Their connections are there, and nothing is said.
    fn new(map: &Map) -> Ends {
        let me =
            |group, shard, member, run| Me { group, shard, member, incarnation: run, accounting: true, times: TIMES };
        let mut a = Links::new(map, me(0, 0, 0, RUNS[0]), None);
        let mut b = Links::new(map, me(1, 1, WHO, RUNS[1]), None);
        let links = [a.link(1, 1), b.link(0, 0)];
        a.connected(links[0], 0xaaaa, MS);
        b.connected(links[1], 0xbbbb, MS);
        let conns = [a.accepted(MS), b.accepted(MS)];
        Ends { a, b, links, conns }
    }

    fn said(from: &mut Links, link: u32) -> Vec<u8> {
        let b = from.unsent(link).to_vec();
        from.sent(link, b.len());
        b
    }

    /// Bound, with `sent` follow-ups from a to b and `got` from b to a; and a's tag for b.
    fn linked(map: &Map, sent: u64, got: u64) -> (Ends, Tag) {
        let mut e = Ends::new(map);
        let hello = Ends::said(&mut e.b, e.links[1]);
        assert!(e.a.hello(e.conns[0], &hello, MS));
        let to_b = answer(&mut e.a);
        let hello = Ends::said(&mut e.a, e.links[0]);
        assert!(e.b.hello(e.conns[1], &hello, MS));
        let to_a = answer(&mut e.b);
        e.a.answered(e.links[0], &to_a, MS);
        e.b.answered(e.links[1], &to_b, MS);
        e.a.settle(MS);
        e.b.settle(MS);
        for f in frames(&Ends::said(&mut e.a, e.links[0])) {
            assert_eq!(e.b.frame(e.conns[1], f, MS), None);
        }
        for f in frames(&Ends::said(&mut e.b, e.links[1])) {
            assert_eq!(e.a.frame(e.conns[0], f, MS), None);
        }
        assert!(e.a.ready(e.links[0]) && e.b.ready(e.links[1]));
        (0..sent).for_each(|n| e.a.push_counted(e.links[0], data(n), MS));
        let mut tag = None;
        for n in 0..got + 1 {
            e.b.push_counted(e.links[1], data(n), MS);
            for f in frames(&Ends::said(&mut e.b, e.links[1])) {
                tag = e.a.frame(e.conns[0], f, MS).map(|t| t.0);
            }
        }
        // One of them ended here, which b is still to hear.
        let tag = tag.unwrap();
        e.a.dispose(tag);
        e.a.resume();
        (e, tag)
    }
}

fn answer(l: &mut Links) -> [u8; ANSWER] {
    match l.todo()[..] {
        [Do::Answer { answer, .. }] => answer,
        ref other => panic!("{other:?}"),
    }
}

fn frames(b: &[u8]) -> Vec<&[u8; FRAME]> {
    assert_eq!(b.len() % FRAME, 0);
    b.chunks(FRAME).map(|f| f.try_into().unwrap()).collect()
}

fn num(b: &[u8], at: usize, n: usize) -> u64 {
    let mut v = [0; 8];
    v[..n].copy_from_slice(&b[at..at + n]);
    u64::from_le_bytes(v)
}

/// Another value in one of these fields, or other bytes.
fn change(b: &mut [u8], fields: &[(usize, usize)], rng: &mut Rng) {
    if rng.chance(20) {
        let end = b.len();
        scar(b, (0, end), rng);
        return;
    }
    let (at, n) = fields[rng.below(fields.len() as u64) as usize];
    let v = near(num(b, at, n), rng);
    b[at..at + n].copy_from_slice(&v.to_le_bytes()[..n]);
}

/// What a's own state is, but for what was refused.
fn state(l: &Links) -> (Now, u64, u64) {
    (l.now(), l.live(), l.highest())
}

/// A Hello to a linked end, or to one that knows nobody.
fn hello(map: &Map, rng: &mut Rng) {
    let known = rng.chance(50);
    let mut e = if known { Ends::linked(map, 2, 2).0 } else { Ends::new(map) };
    let mut h = if known {
        e.b.disconnected(e.links[1], MS);
        e.b.connected(e.links[1], 0xbbbc, MS);
        Ends::said(&mut e.b, e.links[1])
    } else {
        Ends::said(&mut e.b, e.links[1])
    };
    let real = h.clone();
    for _ in 0..rng.below(3) {
        const FIELDS: [(usize, usize); 12] =
            [(0, 4), (4, 2), (6, 2), (8, 4), (12, 4), (16, 8), (24, 8), (32, 8), (32, 8), (40, 2), (42, 1), (44, 4)];
        change(&mut h, &FIELDS, rng);
    }
    if rng.chance(10) {
        h.truncate(rng.below(HELLO as u64) as usize);
    } else if rng.chance(10) {
        h.extend([rng.next() as u8; 70]);
    }
    let was = state(&e.a);
    let conn = e.a.accepted(2 * MS);
    let whole = e.a.hello(conn, &h, 2 * MS);
    let did = e.a.todo();
    let what = format!("known {known}, {h:x?}");
    if h.starts_with(b"SNCL") || h.len() >= HELLO {
        assert!(whole, "{what}");
    } else {
        assert!(!whole && did.is_empty() && state(&e.a) == was, "{what}: {did:?}");
        return;
    }
    let (group, shard, member, run) = (num(&h, 4, 2), num(&h, 6, 2), num(&h, 40, 2), num(&h, 32, 8));
    let peer = matches!((group, shard, member), (1, 0..=1, 0..=1) | (2, 0, 0));
    let fits = h.len() >= HELLO && h[..4] == real[..4] && h[8..16] == real[8..16] && peer && h[42] & 1 == 1;
    // b is alive, so no other run may take its place.
    let same = (group, shard, member) == (1, 1, WHO.into());
    if !fits || known && same && run != RUNS[1] {
        assert_eq!(did, [Do::Close { conn, reset: false }], "{what}");
        assert_eq!(state(&e.a), was, "{what}");
        return;
    }
    let mut answer = [&b"SNCA"[..], &[0; 4], &h[24..32], &RUNS[0].to_le_bytes()].concat();
    answer.resize(ANSWER, 0);
    let mut want = vec![Do::Answer { conn, answer: answer.try_into().unwrap() }];
    if known && same {
        want.insert(0, Do::Close { conn: e.conns[0], reset: false });
    }
    assert_eq!(did, want, "{what}");
    let now = state(&e.a);
    let entry = u64::from(run != 0 && !(known && same));
    let want = Now { entries: was.0.entries + entry, ..was.0 };
    assert_eq!(now, (want, was.1, was.2.max(run)), "{what}");
}

/// The answer to a's Hello.
fn greeting(map: &Map, rng: &mut Rng) {
    let mut e = Ends::new(map);
    let hello = Ends::said(&mut e.a, e.links[0]);
    assert!(e.b.hello(e.conns[1], &hello, MS));
    let mut a = answer(&mut e.b).to_vec();
    let heard = rng.chance(50);
    if heard {
        let hello = Ends::said(&mut e.b, e.links[1]);
        assert!(e.a.hello(e.conns[0], &hello, MS));
        answer(&mut e.a);
    }
    for _ in 0..rng.below(3) {
        change(&mut a, &[(0, 4), (4, 4), (8, 8), (16, 8), (16, 8), (24, 2), (26, 4), (30, 2)], rng);
    }
    match rng.below(20) {
        0 => a.truncate(rng.below(ANSWER as u64) as usize),
        1 => a.extend([rng.next() as u8; 9]),
        _ => {}
    }
    let (was, split) = (state(&e.a), rng.below(1 + a.len() as u64) as usize);
    let link = e.links[0];
    if split > 0 && split < a.len() && split <= ANSWER {
        e.a.answered(link, &a[..split], 2 * MS);
        // It has hung up by then if that was all of an answer.
        if e.a.room(link) {
            e.a.answered(link, &a[split..], 2 * MS);
        }
    } else {
        e.a.answered(link, &a, 2 * MS);
    }
    let did = e.a.todo();
    let what = format!("heard {heard}, {split}, {a:x?}");
    if a.len() < ANSWER {
        assert!(did.is_empty() && state(&e.a) == was, "{what}: {did:?}");
        return;
    }
    let (member, run) = (num(&a, 24, 2), num(&a, 16, 8));
    let ours = a[..4] == *b"SNCA" && u64_at(&a, 8) == 0xaaaa;
    let b = member == WHO.into();
    let taken = ours && member < 2 && !(heard && b && run != RUNS[1]);
    if a.len() > ANSWER || !taken {
        assert!(matches!(did[..], [Do::Hang { link: l, .. }] if l == link), "{what}: {did:?}");
        assert!(!e.a.room(link), "{what}");
    } else {
        assert!(did.is_empty() && e.a.room(link), "{what}: {did:?}");
    }
    // Nothing is bound before the other end has said what it holds.
    let now = state(&e.a);
    assert!((now.0.links_bound, now.0.held_for_peers, now.0.end_owed, now.0.debt, now.1) == (0, 0, 0, 0, 0), "{what}");
}

/// A frame from b, and what a counts then.
fn frame(map: &Map, rng: &mut Rng) {
    let (sent, got) = (rng.below(6), rng.below(6));
    let (mut e, tag) = Ends::linked(map, sent, got);
    let (link, conn) = (e.links[0], e.conns[0]);
    let was = state(&e.a);
    assert_eq!((was.1, was.0.held_for_peers, was.0.end_owed), (sent, got, 1));
    let mut f = [0u8; FRAME];
    let mut set = |at: usize, v: u64| f[at..at + 8].copy_from_slice(&v.to_le_bytes());
    let kind = rng.below(4) as u8;
    match kind {
        0 => (0..8).for_each(|i| set(8 * i, rng.next())),
        1 => [(0, 1 + rng.below(1 + sent)), (24, RUNS[0])].iter().for_each(|&(at, v)| set(at, v)),
        2 => [(0, 0xaaaa), (8, rng.below(1 + sent)), (16, rng.below(4)), (24, RUNS[0]), (32, 1)]
            .iter()
            .for_each(|&(at, v)| set(at, v)),
        _ => [(0, 0xaaaa), (8, rng.below(1 + sent)), (32, rng.below(4))].iter().for_each(|&(at, v)| set(at, v)),
    }
    f[41] = kind;
    if kind == 0 {
        (f[40], f[42]) = (rng.below(20) as u8, [0, 1, 2][rng.below(3) as usize]);
    }
    for _ in 0..rng.below(3) {
        change(
            &mut f,
            &[(0, 8), (8, 8), (16, 8), (24, 8), (32, 4), (36, 4), (40, 1), (41, 1), (42, 1), (44, 4), (48, 8)],
            rng,
        );
    }
    let (w, op) = ([0, 8, 16, 24].map(|at| u64_at(&f, at)), num(&f, 32, 4));
    // A count past the largest number wraps, here as in C++; the other end could as well have said 0.
    if f[41] == 2 && w[2] > u64::MAX / 2 {
        return;
    }
    let did = e.a.frame(conn, &f, 2 * MS);
    let what = format!("{sent} sent, {got} got, {f:x?}");
    assert!(e.a.todo().is_empty(), "{what}");
    let (mut live, mut held) = (sent, got);
    match f[41] {
        0 => {
            let (counts, back) = (f[42] & 1 != 0, f[42] & 2 != 0);
            held += u64::from(counts);
            if back {
                live = sent.saturating_sub(1);
            }
            if back && sent == 0 {
                assert_eq!(did, None, "{what}: nothing here counts it");
            } else {
                let counted = if back {
                    Counted::Here
                } else if counts {
                    Counted::There
                } else {
                    Counted::No
                };
                let (t, d, c) = did.unwrap_or_else(|| panic!("{what}: nothing"));
                assert!(t == tag && c == counted && u64::from(d.epoch) == num(&f, 44, 4), "{what}: {t:?} {c:?}");
                let ids = [d.source.to_bytes(), d.target.to_bytes()].concat();
                let raw = [&f[8..16], &f[..8], &f[24..32], &f[16..24]].concat();
                assert!(ids == raw || ids == f[..32], "{what}: {d:?}");
                let n = usize::from(f[40]).min(16);
                let args = [d.what.args[0].to_le_bytes(), d.what.args[1].to_le_bytes()].concat();
                assert!(args[..n] == f[48..48 + n] && args[n..].iter().all(|b| *b == 0), "{what}: {d:?}");
                assert!(usize::from(d.what.len) == n && u64::from(d.what.op) == op, "{what}: {d:?}");
            }
        }
        1 if w[3] == RUNS[0] => live = sent.saturating_sub(w[0]),
        2 if w[3] == RUNS[0] && w[0] == 0xaaaa && op == 1 => live = w[2] + sent.saturating_sub(w[1]),
        _ => {}
    }
    assert!(f[41] == 0 || did.is_none(), "{what}: {did:?}");
    let now = state(&e.a);
    assert_eq!(now, (Now { remote_live: live, held_for_peers: held, ..was.0 }, live, was.2), "{what}");
    assert!(e.a.ready(link), "{what}");
}

#[test]
fn links() {
    each(
        |_| map(),
        |map, _, rng| match rng.below(4) {
            0 => hello(map, rng),
            1 => greeting(map, rng),
            _ => frame(map, rng),
        },
    );
}
