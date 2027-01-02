//! Requests on the admin port: a line each, of an operator, a witness or the program that moves slots.

use crate::common::Rng;
use crate::common::wire::{ask, call, frame};
use crate::placement::other;
use crate::plane::{Plane, map};
use crate::server::{SHARDS, Server, dial, until_closed};
use crate::{each, scar};
use snc_core::account::{OP_GET, TYPE_ID, create_args};
use snc_core::testdir::{ID, free_ports};
use snc_core::{ObjectId, Status};

const REQUESTS: [&str; 20] = [
    "HEALTH",
    "GAUGES",
    "GAUGES 1",
    "STATUS",
    "RESOURCES",
    "AUDIT",
    "AUDIT all.txt",
    "PROMOTE",
    "PROMOTE 1 11111111111111111111111111111111",
    "PROMOTE FORCE 1",
    "DEBUG STALL 0 100",
    "MOVE ROLE",
    "MOVE REFRESH",
    "MOVE STATES",
    "MOVE INFO 7",
    "MOVE HAVE 7",
    "MOVE UNSEAL 7",
    "MOVE ACTIVATE 7",
    "MOVE SEAL 7 00000000000000aa 1 2 authority=7e57a07e",
    "MOVE EXPORT 7 00000000000000aa 0 1 0000000000000007-0000000000000001:1:256:1:77:-",
];
const STAGE: &str = "MOVE STAGE 7 00000000000000aa 1 2 authority=7e57a07e 0 1 99 1 \
                     0000000100000007-0000000000000001:1:256:1:77:0011";

/// A number as Rust and C++ both read one, in that base.
fn number(v: &str, base: u32, most: u64) -> Option<u64> {
    u64::from_str_radix(v.strip_prefix('+').unwrap_or(v), base).ok().filter(|&n| n <= most && !v.starts_with("++"))
}

fn signed(v: &str) -> Option<i64> {
    let (sign, digits) = v.strip_prefix('-').map_or((1, v), |d| (-1, d));
    let n = number(digits, 10, 1 << 31)? as i64 * sign;
    (i32::try_from(n).is_ok() && !v.starts_with("-+")).then_some(n)
}

fn named(v: &str) -> Option<u64> {
    let digits = v.strip_prefix("authority=")?;
    let low = (1..=16).contains(&digits.len()) && digits.bytes().all(|c| b"0123456789abcdef".contains(&c));
    low.then(|| u64::from_str_radix(digits, 16).unwrap())
}

fn object(v: &str) -> Option<()> {
    let [id, version, type_id, schema, crc, payload] = v.split(':').collect::<Vec<_>>()[..] else { return None };
    id.parse::<ObjectId>().ok()?;
    number(version, 10, u64::MAX)?;
    number(type_id, 10, u32::MAX.into())?;
    number(schema, 10, u16::MAX.into())?;
    number(crc, 10, u32::MAX.into())?;
    let hex =
        payload.len() % 2 == 0 && !payload.is_empty() && payload.bytes().all(|c| b"0123456789abcdef".contains(&c));
    (hex || ["-", "~"].contains(&payload)).then_some(())
}

fn objects(mut words: std::str::SplitAsciiWhitespace) -> Option<()> {
    let n = words.next().filter(|n| n.len() <= 19 && n.bytes().all(|c| c.is_ascii_digit()))?;
    (0..n.parse::<u64>().ok()?).try_for_each(|_| object(words.next()?))
}

/// How the answer to a line begins.
fn model(line: &str) -> &'static str {
    const UNKNOWN: &str = "NO unknown request";
    let (verb, arg) = line.split_once(' ').map_or((line, None), |(v, a)| (v, Some(a)));
    match (verb, arg) {
        ("HEALTH" | "STATUS", None) => "role=n term=0 ",
        ("GAUGES", None | Some("")) => "shards=2 ",
        ("GAUGES", Some(a)) => {
            let at = number(a.trim_start_matches([' ', '\t', '\x0b', '\x0c', '\r']), 10, u64::from(SHARDS) - 1);
            if at.is_some() { "shards=2 " } else { "NO GAUGES [shard], shard < 2" }
        }
        ("RESOURCES", None) => "rss_kb=",
        ("AUDIT", None | Some("")) => "AUDIT ",
        ("AUDIT", _) => "NO AUDIT NAME needs --audit-dir",
        ("PROMOTE", _) => "NO not a standby",
        ("MOVE", Some(a)) => moves(a).unwrap_or("NO bad request"),
        _ => UNKNOWN,
    }
}

fn moves(line: &str) -> Option<&'static str> {
    let mut w = line.split_ascii_whitespace();
    let verb = w.next().unwrap_or_default();
    match verb {
        "ROLE" => return Some("ROLE p 1 7e57a07e"),
        "REFRESH" => return Some("OK 1"),
        "STATES" => return Some("STATES "),
        _ => {}
    }
    let slot = number(w.next()?, 10, 4095)?;
    Some(match verb {
        "INFO" => "INFO ",
        "HAVE" => "HAVE ",
        "UNSEAL" => "OK ",
        "ACTIVATE" => {
            if slot < 2048 {
                "OK "
            } else {
                "NO "
            }
        }
        "SEAL" => {
            number(w.next()?, 16, u64::MAX)?;
            number(w.next()?, 10, u16::MAX.into())?;
            number(w.next()?, 10, u64::MAX)?;
            named(w.next()?)?;
            "NO not the step of the move in progress"
        }
        "EXPORT" => {
            number(w.next()?, 16, u64::MAX)?;
            let last = signed(w.next()?)? != 0;
            objects(w)?;
            if last || slot >= 2048 { "NO E_" } else { "OBJS " }
        }
        "STAGE" => {
            number(w.next()?, 16, u64::MAX)?;
            number(w.next()?, 10, u16::MAX.into())?;
            number(w.next()?, 10, u64::MAX)?;
            named(w.next()?)?;
            signed(w.next()?)?;
            number(w.next()?, 10, u64::MAX)?;
            number(w.next()?, 10, u64::MAX)?;
            objects(w)?;
            "NO not the step of the move in progress"
        }
        _ => "NO unknown request",
    })
}

/// Another line, and whether the answer to it can be told.
fn damage(line: &str, rng: &mut Rng) -> (Vec<u8>, bool) {
    if rng.chance(15) {
        let mut b = line.as_bytes().to_vec();
        let end = b.len();
        scar(&mut b, (0, end), rng);
        return (b, false);
    }
    let mut words: Vec<String> = line.split(' ').map(Into::into).collect();
    let (at, to) = (rng.below(words.len() as u64) as usize, rng.below(words.len() as u64) as usize);
    match rng.below(9) {
        0 => drop(words.remove(at)),
        1 => words.insert(at, words[at].clone()),
        2 => words.swap(at, to),
        3 => words.truncate(at),
        4 => words.push(other("7", rng)),
        5 => {
            let mut parts: Vec<String> = words[at].split(':').map(Into::into).collect();
            let p = rng.below(parts.len() as u64) as usize;
            parts[p] = other(&parts[p], rng);
            words[at] = parts.join(":");
        }
        6 => words[at] = words[at].to_lowercase(),
        _ => words[at] = other(&words[at], rng),
    }
    (words.join(" ").into_bytes(), true)
}

#[test]
fn admin() {
    let plane = Plane::new(map(1, [free_ports(SHARDS), free_ports(SHARDS)]));
    let s = Server::in_cluster("admin", &plane, &[]);
    let mut c = dial(s.port);
    let create = |_| {
        let r = call(&mut c, frame(2, 0, TYPE_ID, 0, ObjectId::NULL, 0, &create_args(5, 1, b"a@b", b"n")));
        assert_eq!(r.status, Status::Ok as u16);
        r.id
    };
    let ids: Vec<_> = (0..64).map(create).collect();
    let state = || {
        let mut c = dial(s.port);
        let all: Vec<_> = ids.iter().map(|id| call(&mut c, frame(1, 0, OP_GET, 0, *id, 0, &[])).body).collect();
        let status = ask(s.admin(), "STATUS");
        let fixed = status.split(' ').filter(|w| !w.starts_with("leases=") && !w.starts_with("writes_waiting="));
        (all, fixed.collect::<Vec<_>>().join(" "), ask(s.admin(), "AUDIT"), ask(s.admin(), "MOVE STATES"))
    };
    let before = state();
    assert!(before.1.contains("term=0") && ask(s.admin(), "MOVE ROLE").contains(&format!("{ID:x}")), "{before:?}");
    each(
        |_| (),
        |(), i, rng| {
            let good = if rng.chance(10) { STAGE } else { REQUESTS[rng.below(20) as usize] };
            let (mut line, known) = if rng.chance(10) { (good.into(), true) } else { damage(good, rng) };
            line.retain(|&b| b != b'\n');
            let shown = String::from_utf8_lossy(&line).into_owned();
            match i % 4096 {
                // A line that does not end is not answered, and one that is too long is.
                0 => assert!(until_closed(s.admin(), &[&line], false).is_empty(), "{shown}"),
                1 => assert!(until_closed(s.admin(), &[&line], true).is_empty(), "{shown}"),
                2 => {
                    let long = [b"STATUS ", &vec![b'7'; (64 << 10) + rng.below(99_999) as usize][..]].concat();
                    let said = until_closed(s.admin(), &[&long], false);
                    assert!(said.is_empty() || said == b"NO line too long\n", "{:?}", String::from_utf8_lossy(&said));
                }
                _ => {
                    line.push(b'\n');
                    let cut = rng.below(line.len() as u64) as usize;
                    let (a, b) = if rng.chance(5) { line.split_at(cut) } else { (&line[..], &[][..]) };
                    let said = String::from_utf8(until_closed(s.admin(), &[a, b], false)).unwrap();
                    assert!(said.ends_with('\n') && said.matches('\n').count() == 1, "{shown}: {said}");
                    assert!(!known || said.starts_with(model(&shown)), "{shown}: {said}, not {}", model(&shown));
                }
            }
        },
    );
    assert_eq!(state(), before);
    drop(c);
    s.end();
}
