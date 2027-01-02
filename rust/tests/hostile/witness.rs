//! Requests to a witness: a line each. What an acceptor promised and accepted is the cluster's memory, so a small model
//! of it says every answer, and what the state file holds at the end.

use std::collections::BTreeMap;
use std::fs;
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::thread::sleep;
use std::time::Duration;

use crate::common::Rng;
use crate::placement::other;
use crate::server::until_closed;
use crate::{MEMORY_KB, each, high_water, near, scar, scratch};
use snc_core::testdir::free_ports;
use snc_core::witness::paxos::{Acceptor, Offline, Value};

type Machines = BTreeMap<Vec<u8>, Acceptor>;
/// What the witness knows as the placement.
const MAP: &str = "any text";

fn space(b: &u8) -> bool {
    b" \t\n\x0b\x0c\r".contains(b)
}

/// The next word, and what follows it.
fn word(b: &[u8]) -> Option<(&[u8], &[u8])> {
    let b = &b[b.iter().position(|b| !space(b))?..];
    Some(b.split_at(b.iter().position(space).unwrap_or(b.len())))
}

fn number(b: &[u8]) -> Option<(u64, &[u8])> {
    let (w, rest) = word(b)?;
    let digits = w.iter().all(u8::is_ascii_digit).then(|| str::from_utf8(w).unwrap());
    Some((digits?.parse().ok()?, rest))
}

fn value(b: &[u8]) -> Option<Value> {
    let (version, rest) = number(b)?;
    let body = &rest[rest.iter().take_while(|b| **b == b' ').count()..];
    Some(Value { version, body: if body == b"-" { Vec::new() } else { body.to_vec() } })
}

fn text(v: &Value) -> Vec<u8> {
    let body: &[u8] = if v.body.is_empty() { b"-" } else { &v.body };
    [format!("{} ", v.version).as_bytes(), body].concat()
}

/// A new instance: nothing of the one before it counts.
fn open(a: &mut Acceptor, version: u64) {
    if version > a.open {
        *a = Acceptor { chosen: a.chosen.clone(), open: version, promised: 0, ballot: 0, accepted: Value::default() };
    }
}

fn learn(all: &mut Machines, machine: &[u8], v: &Value) {
    if v.version > all.get(machine).map_or(0, |a| a.chosen.version) {
        let a = all.entry(machine.to_vec()).or_default();
        a.chosen = v.clone();
        open(a, v.version.saturating_add(1));
    }
}

/// The answer to an acceptor's request; None: it is a bad one.
fn paxos(all: &mut Machines, verb: &[u8], rest: &[u8]) -> Option<Vec<u8>> {
    let (machine, rest) = word(rest)?;
    if verb == b"READ" {
        let v = all.get(machine).map(|a| a.chosen.clone()).unwrap_or_default();
        return Some([b"STATE ", &text(&v)[..]].concat());
    }
    if verb == b"COMMIT" {
        learn(all, machine, &value(rest)?);
        return Some(b"OK".to_vec());
    }
    let (version, rest) = number(rest)?;
    let (ballot, rest) = number(rest)?;
    let v = value(rest)?;
    let prepare = verb == b"PREPARE";
    if version == 0 || v.version != if prepare { version - 1 } else { version } {
        return None;
    }
    if prepare {
        learn(all, machine, &v);
    }
    let a = all.entry(machine.to_vec()).or_default();
    if version <= a.chosen.version {
        return Some([b"LATE ", &text(&a.chosen)[..]].concat());
    }
    if version < a.open {
        return Some(b"NO behind".to_vec());
    }
    open(a, version);
    if ballot < a.promised || prepare && ballot == a.promised {
        return Some(format!("NACK {}", a.promised).into_bytes());
    }
    a.promised = ballot;
    if prepare {
        return Some([format!("PROMISE {} ", a.ballot).as_bytes(), &text(&a.accepted)].concat());
    }
    (a.ballot, a.accepted) = (ballot, v);
    Some(b"ACCEPTED".to_vec())
}

/// How the answer to any other line begins.
fn rest_of(verb: &[u8], rest: &[u8]) -> &'static str {
    let sub = word(rest).unwrap_or((b"", b""));
    let ok = |yes, no| move |is: bool| if is { yes } else { no };
    let body = |b: &[u8]| b[b.iter().take_while(|b| **b == b' ').count()..].to_vec();
    match (verb, sub.0) {
        (b"HEALTH", _) => "OK cert_days=",
        (b"PLACEMENT", b"GET") => "MAP any text\n",
        (b"PLACEMENT", b"SYNC") => "STATE 1 any text\n",
        (b"PLACEMENT", b"INIT") => match body(sub.1) {
            b if b == MAP.as_bytes() => "OK\n",
            b if b.is_empty() => "NO bad request\n",
            _ => "NO already initialised\n",
        },
        (b"PLACEMENT", b"CAS") => {
            ok("NO version 1\n", "NO bad request\n")(number(sub.1).is_some_and(|(n, b)| n > 0 && !body(b).is_empty()))
        }
        (b"LEASES", b"ID") => "ID ",
        (b"LEASES", b"TAKE") => {
            ok("BLOCK ", "NO bad request\n")(number(sub.1).is_some_and(|(n, _)| (1..=1 << 32).contains(&n)))
        }
        (b"PLACEMENT" | b"LEASES", _) => "NO bad request\n",
        // It watches no group.
        (b"SLOT" | b"READY" | b"NOTREADY" | b"DEGRADE" | b"SYNCED", _) => "NO ",
        _ => "NO unknown request\n",
    }
}

struct Worker<'a> {
    w: u64,
    ends: &'a Mutex<Machines>,
    machines: Machines,
    /// How many of its machines are done for: their version can go no higher.
    spent: u64,
}

impl Drop for Worker<'_> {
    fn drop(&mut self) {
        self.ends.lock().unwrap().append(&mut self.machines);
    }
}

impl Worker<'_> {
    fn name(&self, rng: &mut Rng) -> Vec<u8> {
        format!("t{}/{}", self.w, self.spent + rng.below(3)).into_bytes()
    }

    fn line(&self, rng: &mut Rng) -> (Vec<u8>, bool) {
        let bytes = |rng: &mut Rng| {
            let n = if rng.chance(1) { rng.below(40_000) } else { rng.below(40) };
            (0..n).map(|_| rng.next() as u8).filter(|b| *b != b'\n').collect::<Vec<_>>()
        };
        let machine = self.name(rng);
        let a = self.machines.get(&machine).cloned().unwrap_or_default();
        let (version, ballot) = (a.chosen.version + 1, a.promised + rng.below(3));
        let v = |version, body| text(&Value { version, body });
        let wide = rng.chance(1) && rng.chance(1);
        let off = |n: u64, rng: &mut Rng| match rng.below(4) {
            _ if wide => near(n, rng),
            0 => (n + rng.below(5)).saturating_sub(2),
            _ => n,
        };
        let (version, ballot) = (off(version, rng), off(ballot, rng));
        let body = bytes(rng);
        let line = match rng.below(10) {
            0..4 => {
                let base = if version == a.chosen.version + 1 {
                    text(&a.chosen)
                } else {
                    v(off(version.max(1) - 1, rng), body)
                };
                [b"PREPARE ", &machine[..], format!(" {version} {ballot} ").as_bytes(), &base].concat()
            }
            4..7 => {
                let of = off(version, rng);
                [b"ACCEPT ", &machine[..], format!(" {version} {ballot} ").as_bytes(), &v(of, body)].concat()
            }
            7 => [b"COMMIT ", &machine[..], b" ", &v(version, body)].concat(),
            8 => [b"READ ", &machine[..]].concat(),
            _ => {
                let n = rng.below(1 << 20);
                let all = [
                    "PLACEMENT GET".into(),
                    "PLACEMENT SYNC MOVE".into(),
                    format!("PLACEMENT INIT {MAP}"),
                    format!("PLACEMENT INIT {n}"),
                    format!("PLACEMENT CAS {} {n}", 2 + n),
                    format!("LEASES TAKE {n}"),
                    "LEASES ID".into(),
                    "SLOT 1111 127.0.0.1:77 0".into(),
                    "READY 1111 1 0 after=7".into(),
                    "NOTREADY 1111 1 0 after=7".into(),
                    "DEBUG HOLD".into(),
                    "HEALTH".into(),
                ];
                return (all[rng.below(12) as usize].clone().into_bytes(), true);
            }
        };
        (line, false)
    }

    /// A word gone, another one in its place, or other bytes behind the machine's name: that stays one of this worker's.
    fn damage(&self, line: &mut Vec<u8>, rng: &mut Rng) {
        let keep = if line.starts_with(b"PLACEMENT") || line.starts_with(b"LEASES") { 0 } else { 2 };
        let mut words: Vec<Vec<u8>> = line.split(|b| *b == b' ').map(Into::into).collect();
        let at = rng.below(words.len() as u64) as usize;
        let text = |w: &[u8]| String::from_utf8_lossy(w).into_owned();
        match rng.below(6) {
            0 if at >= keep => drop(words.remove(at)),
            1 if at >= keep => words.insert(at, words[at].clone()),
            2 if at >= keep => words[at] = other(&text(&words[at]), rng).into_bytes(),
            3 => words.truncate(at),
            4 if keep == 0 || words.len() > 2 => {
                let from = words[..keep].iter().map(|w| w.len() + 1).sum();
                let end = line.len();
                if from < end {
                    scar(line, (from, end), rng);
                    line.iter_mut().filter(|b| **b == b'\n').for_each(|b| *b = b'\r');
                }
                return;
            }
            _ => {
                words[0] =
                    [&b"PREPARE"[..], b"ACCEPT", b"COMMIT", b"READ", b"", b"prepare"][rng.below(6) as usize].into()
            }
        }
        *line = words.join(&b' ');
    }
}

struct Process(Child);

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn witness() {
    let dir = scratch("witness", 0);
    fs::create_dir(dir.path()).unwrap();
    let (state, log) = (dir.path().join("state"), dir.path().join("log"));
    let port = free_ports(1);
    let out = fs::File::create(&log).unwrap();
    let child = Command::new(env!("CARGO_BIN_EXE_snc_rs_witness"))
        .args(["--port", &port.to_string(), "--new-state", "1", "--state"])
        .arg(&state)
        .stdout(Stdio::null())
        .stderr(out)
        .spawn();
    let mut p = Process(child.unwrap());
    while std::net::TcpStream::connect(("127.0.0.1", port)).is_err() {
        assert!(p.0.try_wait().unwrap().is_none(), "{}", fs::read_to_string(&log).unwrap());
        sleep(Duration::from_millis(20));
    }
    let ask = |line: &[u8]| until_closed(port, &[line, b"\n"], false);
    assert_eq!(ask(format!("PLACEMENT INIT {MAP}").as_bytes()), b"OK\n");
    let ends = Mutex::new(Machines::new());
    each(
        |w| Worker { w, ends: &ends, machines: Machines::new(), spent: 0 },
        |own, i, rng| {
            let (mut line, known) = own.line(rng);
            if rng.chance(40) {
                own.damage(&mut line, rng);
                // Without a name of its own it could be another's.
                let own_name = || word(&line).and_then(|w| word(w.1)).is_none_or(|w| w.0.starts_with(b"t"));
                if known && word(&line).is_some_and(|w| [&b"PREPARE"[..], b"ACCEPT", b"COMMIT"].contains(&w.0))
                    || !known && !own_name()
                {
                    return;
                }
            }
            let map = word(&line).and_then(|w| word(w.1)).filter(|w| w.0 == b"CAS").and_then(|w| number(w.1));
            if map.is_some_and(|n| n.0 == 1) {
                return; // it may change the map to any text
            }
            let shown = String::from_utf8_lossy(&line[..line.len().min(300)]).into_owned();
            if i % 4096 == 7 {
                // It is answered once its 500 ms are over, or at the end of what comes, but nothing is done.
                let said = until_closed(port, &[&line], rng.chance(50));
                return assert_eq!(said, b"NO bad request\n", "{shown}");
            }
            let said = ask(&line);
            let (verb, rest) = word(&line).unwrap_or_default();
            if matches!(verb, b"READ" | b"PREPARE" | b"ACCEPT" | b"COMMIT") {
                if known {
                    return; // of one of the witness's own
                }
                let want = paxos(&mut own.machines, verb, rest).unwrap_or(b"NO bad request".to_vec());
                let want = [&want[..], b"\n"].concat();
                assert!(
                    said == want,
                    "{shown}: {:?}, not {:?}",
                    String::from_utf8_lossy(&said),
                    String::from_utf8_lossy(&want)
                );
                let end = |a: &Acceptor| {
                    a.chosen.version > u64::MAX / 2 || a.open > u64::MAX / 2 || a.promised > u64::MAX / 2
                };
                if own.machines.values().any(end) {
                    own.spent += 3;
                    ends.lock().unwrap().append(&mut own.machines);
                }
            } else {
                let want = rest_of(verb, rest);
                assert!(
                    said.starts_with(want.as_bytes()) && said.ends_with(b"\n"),
                    "{shown}: {:?}, not {want}",
                    String::from_utf8_lossy(&said)
                );
            }
        },
    );
    assert_eq!(ask(b"PLACEMENT SYNC"), format!("STATE 1 {MAP}\n").as_bytes());
    let most = high_water(&p.0.id().to_string());
    assert!(most < MEMORY_KB && p.0.try_wait().unwrap().is_none());
    println!("the witness held at most {most} KiB");
    drop(p);
    assert!(!fs::read_to_string(&log).unwrap().contains("panicked"));
    let kept = Offline::read(&state, "ha/0").unwrap();
    let all = ends.into_inner().unwrap();
    assert!(!all.is_empty());
    for (m, a) in all {
        assert_eq!(kept.acceptor(&m), a, "{}", String::from_utf8_lossy(&m));
    }
}
