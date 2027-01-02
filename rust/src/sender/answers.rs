//! What a primary makes of a standby's bytes: the answer to its Hello, and the acknowledgements after it. Each input is
//! made from a real answer, and a small model of docs/REPLICATION.md says where the link and the primary stand then.

use std::net::{Shutdown, TcpListener};
use std::path::Path;

use super::*;
use crate::ObjectId;
use crate::each::{each, near, scar};
use crate::replica::Line;
use crate::rng::Rng;
use crate::wal::{RecType, Record, encode, record_size};

const HERE: u64 = 0x7e57;
/// Records 6 to 10 are in memory, and the disk has none.
const FIRST: u64 = 6;
const NEXT: u64 = 11;

fn record(lsn: u64) -> Vec<u8> {
    let (id, rec_type, payload) = (ObjectId::new(1, 1), RecType::Update, &[lsn as u8; 9]);
    let r = Record { lsn, rec_type, type_id: 1, id, version: lsn, schema_ver: 1, group_next: false, payload };
    let mut b = vec![0; record_size(payload.len())];
    encode(&r, &mut b);
    b
}

fn sender() -> Sender {
    let none = Path::new("/dev/shm/snc-rs-no-log");
    let line = Arc::new(Line::new(none, HERE, Some([7; 16]), true, channel().0));
    let about = About { uuid: [1; 16], shard: 0, shards: 1, slot_crc: 2, term: 3, line };
    let (host, timeout) = ("127.0.0.1".into(), Duration::ZERO);
    let (name, cpus) = (String::new(), Vec::new());
    let to = Replica { host, name, port: 1, sync: true, timeout, witnessed: true, retain: 1 << 20, catchup: 0, cpus };
    Sender::new(about, to, FIRST).unwrap()
}

/// As it is once it has sent its Hello, with the standby's end of the connection.
fn asked(s: &mut Sender, l: &TcpListener, acked: u64) -> TcpStream {
    s.state = State::Down(0);
    s.kept.clear();
    (s.kept_bytes, s.next, s.acked, s.left) = (0, FIRST, acked, 0);
    (s.regressed, s.lost, s.fenced, s.lease_until, s.lent_until) = (false, false, false, 0, 0);
    for (first, last) in [(6, 7), (8, 8), (9, 10)] {
        let frame = [vec![0; HEADER], (first..=last).flat_map(record).collect()].concat();
        s.flushed(Chunk { first, last, frame });
    }
    let c = TcpStream::connect(l.local_addr().unwrap()).unwrap();
    c.set_nonblocking(true).unwrap();
    s.epoll.add(c.as_raw_fd(), EPOLLIN, 1).unwrap();
    s.state = State::Asked(c.into(), boot_ns(), [0; ANSWER], 0);
    let (there, _) = l.accept().unwrap();
    there.set_nodelay(true).unwrap();
    there
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Stands {
    Asks,
    /// Nothing but the time of the next dial is changed.
    Refused,
    Fenced,
    /// The standby holds what this primary does not.
    Lost,
    /// Its last record is ours, or it says nothing of it.
    Live,
    /// The disk is asked for what it lacks, or about its last record.
    Reads,
}

fn model(a: &[u8], next: u64) -> Stands {
    if a.len() < ANSWER {
        return Stands::Asks;
    }
    let (crc, has) = (u32_at(a, 12), le64(&a[16..]).max(1));
    match u32_at(a, 8) {
        _ if a[..8] != *MAGIC => Stands::Refused,
        0 if le64(&a[24..]) == HERE => match has - 1 {
            _ if has > next => Stands::Lost,
            last if last + 1 < FIRST || last < FIRST && crc != 0 => Stands::Reads,
            last if crc != 0 && u32_at(&record(last), 0) != crc => Stands::Lost,
            _ => Stands::Live,
        },
        TERM => Stands::Fenced,
        _ => Stands::Refused,
    }
}

fn change(b: &mut [u8], rng: &mut Rng) {
    if rng.chance(20) {
        scar(b, (0, ANSWER), rng);
        return;
    }
    let (at, n) = [(0, 8), (8, 4), (8, 4), (12, 4), (16, 8), (16, 8), (24, 8)][rng.below(7) as usize];
    let mut v = [0; 8];
    v[..n].copy_from_slice(&b[at..at + n]);
    let v = if at == 8 && rng.chance(50) { rng.below(7) } else { near(u64::from_le_bytes(v), rng) };
    b[at..at + n].copy_from_slice(&v.to_le_bytes()[..n]);
}

#[test]
fn a_primary_takes_no_more_than_its_standby_may_say() {
    each(
        |_| (sender(), TcpListener::bind("127.0.0.1:0").unwrap()),
        |(s, l), _, rng| {
            let last = [0, 3, 6, 7, 8, 9, 10][rng.below(7) as usize];
            let crc = if last == 0 { 0 } else { u32_at(&record(last), 0) };
            let acked = rng.below(NEXT);
            let mut a =
                [&MAGIC[..], &[0; 4], &crc.to_le_bytes(), &(last + 1).to_le_bytes(), &HERE.to_le_bytes()].concat();
            (0..rng.below(3)).for_each(|_| change(&mut a, rng));
            if rng.chance(5) {
                a.truncate(rng.below(ANSWER as u64) as usize);
            }
            let mut there = asked(s, l, acked);
            let split = if rng.chance(20) { rng.below(1 + a.len() as u64) as usize } else { a.len() };
            there.write_all(&a[..split]).unwrap();
            s.poll();
            let want = model(&a, NEXT);
            // What it says it holds counts for nothing while its last record is not known to be ours.
            let early = want == Stands::Reads && le64(&a[16..]) > 1 && u32_at(&a, 12) != 0;
            let ack = [NEXT - 1, 0, 0, 0].map(u64::to_le_bytes).concat();
            there.write_all(&[&a[split..], if early { &ack } else { &[] }].concat()).unwrap();
            s.poll();
            while want == Stands::Reads && s.live() {
                s.poll(); // what the disk shows is known a little later
            }
            let what = format!("{acked} acknowledged, {a:x?}");
            let stands = match &s.state {
                State::Asked(..) => Stands::Asks,
                State::Live(_) => Stands::Live,
                _ if s.fenced => Stands::Fenced,
                _ if s.lost => Stands::Lost,
                _ => Stands::Refused,
            };
            // The disk has no such record: the standby needs a copy.
            assert_eq!(stands, if want == Stands::Reads { Stands::Lost } else { want }, "{what}");
            let mut holds = acked;
            let has = if a.len() < ANSWER { 0 } else { le64(&a[16..]).max(1) - 1 };
            // Of a record it cannot be asked about it is believed.
            if stands == Stands::Live || want == Stands::Reads && (has == 0 || u32_at(&a, 12) == 0) {
                holds = acked.max(has);
                assert_eq!(s.regressed, has < acked, "{what}");
            }
            assert_eq!(s.acked, holds, "{what}");
            if stands != Stands::Live {
                // A standby that ends the connection, or goes on talking, changes nothing.
                let _ = there.write_all(&[9; 70]);
                let _ = there.shutdown(Shutdown::Write);
                if stands != Stands::Asks {
                    s.poll();
                    assert!(s.acked == holds && !s.live(), "{what}");
                }
                return;
            }
            // Acknowledgements, which may come in any pieces. A standby is believed what it says it holds.
            let mut said = Vec::new();
            let mut pings = 0;
            for _ in 0..rng.below(5) {
                let of = |v: u64, rng: &mut Rng| if rng.chance(70) { v } else { near(v, rng) };
                let (now, reads) = (of(rng.below(NEXT), rng), of(0, rng));
                let ping = of(boot_ns(), rng) % (u64::MAX / 2);
                said.extend([now, reads, of(0, rng), ping].iter().flat_map(|v| v.to_le_bytes()));
                (holds, pings) = (holds.max(now), pings.max(ping));
            }
            let cut = rng.below(1 + said.len() as u64) as usize;
            there.write_all(&said[..cut]).unwrap();
            s.poll();
            there.write_all(&said[cut..]).unwrap();
            s.poll();
            assert!(s.live() && !s.lost && !s.fenced, "{what}, {said:x?}");
            assert_eq!(s.acked, holds, "{what}, {said:x?}");
            let counts = if pings == 0 { 0 } else { pings + LEASE_HERE };
            assert_eq!((s.lease_until, s.lent_until), (counts, 0), "{what}, {said:x?}");
        },
    );
}
