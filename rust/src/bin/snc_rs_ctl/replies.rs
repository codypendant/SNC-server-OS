//! One reply to a step of a move is not what it should be. Whatever it says, the move goes on only by what the nodes did
//! answer, and the destination is sent just what the source gave.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::thread;

use super::*;
use crate::each::{each, near, scar};
use crate::rng::Rng;

const SLOT: u16 = 7;
const ID: u64 = 0xa;
const AUTHORITY: u64 = 0x7e57;

/// The nodes and the control plane, which all answer here.
#[derive(Default)]
struct World {
    /// What each answers to a request that begins like that.
    rules: Vec<(&'static str, String)>,
    /// How the request begins whose reply is another one, how many like it come first, and that reply.
    bad: (&'static str, usize, Option<Vec<u8>>),
    /// What was asked at which port, and what the other end can have read.
    log: Vec<(u16, String, String)>,
    /// Who is no primary.
    standby: u16,
}

impl World {
    fn answer(&mut self, port: u16, line: String) -> Vec<u8> {
        let real = self.rules.iter().find(|(start, _)| line.starts_with(start)).map_or("NO", |r| &r.1);
        let real = if line == "MOVE ROLE" && port == self.standby { "ROLE s 5 0" } else { real };
        let real = (real.to_string() + "\n").into_bytes();
        let before = self.log.iter().filter(|l| l.1.starts_with(self.bad.0)).count();
        let bad = line.starts_with(self.bad.0) && before == self.bad.1;
        let said = if bad { self.bad.2.take().unwrap_or(real) } else { real };
        let first = said.iter().position(|b| *b == b'\n').map_or(&[][..], |n| &said[..n]);
        self.log.push((port, line, String::from_utf8_lossy(first).into_owned()));
        said
    }
}

fn listen(w: &Arc<Mutex<World>>) -> u16 {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let w = w.clone();
    thread::spawn(move || {
        for mut s in l.incoming().map(Result::unwrap) {
            let mut line = String::new();
            let _ = BufReader::new(&s).read_line(&mut line);
            let said = w.lock().unwrap().answer(port, line.trim_end_matches('\n').into());
            let _ = s.write_all(&said);
        }
    });
    port
}

struct Worker {
    world: Arc<Mutex<World>>,
    control: u16,
    /// Two of group 0, then two of group 1.
    nodes: [u16; 4],
}

fn words(line: &str) -> Vec<&str> {
    line.split_ascii_whitespace().collect()
}

fn hex(v: &str) -> Option<u64> {
    u64::from_str_radix(v, 16).ok()
}

/// INFO as the node has it, if it is whole: the phase, by which move, whether durable, whether it serves.
fn info(said: &str) -> Option<(u8, u64, bool, bool)> {
    let w = words(said.strip_prefix("INFO ")?);
    let all =
        (0..12).all(|i| w.get(i).is_some_and(|w| if i == 2 { hex(w).is_some() } else { w.parse::<u64>().is_ok() }));
    all.then(|| (w[0].parse::<u64>().unwrap() as u8, hex(w[2]).unwrap(), w[6].parse() != Ok(0), w[7].parse() != Ok(0)))
}

fn object(n: u64) -> String {
    format!("{:016x}-{:016x}:{}:256:1:{}:{}", n + 1, n, n + 3, n * 7, "00ff".repeat(n as usize % 3 + 1))
}

impl Worker {
    fn map(&self, state: &str) -> String {
        let [a, b, c, d] = self.nodes.map(|p| format!("127.0.0.1:{p}"));
        let (cluster, x, y) = ("ab".repeat(16), "11".repeat(16), "22".repeat(16));
        let owner = if state == "committed" { 1 } else { 0 };
        format!(
            "v2 cluster={cluster} epoch={} nodes=1@{a},2@{b},3@{c},4@{d} groups=2/{x}/1:10:0+2:20:0,2/{y}/3:30:0+4:40:0 \
             slots=0*{SLOT},{owner}*1,0*2040,1*2048 move={ID:016x}:{SLOT}:0:1:6:{state}{}",
            if state == "committed" { 6 } else { 5 },
            if state == "committed" { format!(" arrived={SLOT}:{ID:x}:6") } else { String::new() }
        )
    }
}

/// Another reply in place of `real`.
fn damage(real: &str, rng: &mut Rng) -> Vec<u8> {
    let mut w: Vec<String> = real.split(' ').map(Into::into).collect();
    let at = rng.below(w.len() as u64) as usize;
    match rng.below(8) {
        0 => drop(w.remove(at)),
        1 => w.insert(at, w[at].clone()),
        2 => w[at] = "0".into(),
        3 => {
            let n = if w[at].starts_with("00") { hex(&w[at]) } else { w[at].parse().ok() };
            w[at] = near(n.unwrap_or(1), rng).to_string();
        }
        4 => {
            w = vec![
                ["NO", "OK", "", "NO E_LINEAGE", "ROLE p", "ROLE m", "NO proof=missing"][rng.below(7) as usize].into(),
            ]
        }
        5 => w.truncate(at),
        _ => {}
    }
    let mut b = (w.join(" ") + "\n").into_bytes();
    match rng.below(6) {
        0 => b.truncate(rng.below(b.len() as u64) as usize),
        1 | 2 => {
            let end = b.len();
            scar(&mut b, (0, end), rng);
        }
        3 => b.extend(b"OK\n"),
        _ => {}
    }
    b
}

/// Whether the log allows that the move goes to `to`; None: to be given up, or over.
fn allows(log: &[(u16, String, String)], nodes: &[u16; 4], state: &str, to: Option<&str>) -> bool {
    let said = |start: &str, ports: &[u16]| {
        let of = log.iter().filter(|(p, line, _)| line.starts_with(start) && ports.contains(p));
        of.map(|(_, line, said)| (line.clone(), said.clone())).collect::<Vec<_>>()
    };
    let (from, dest) = (&nodes[..2], &nodes[2..]);
    let role = said("MOVE ROLE", from)
        .iter()
        .find_map(|s| Some(words(s.1.strip_prefix("ROLE p")?).get(1).and_then(|w| hex(w)).unwrap_or(0)));
    let export = said("MOVE EXPORT", from).last().map(|s| s.1.clone()).unwrap_or_default();
    let named = words(&export).get(3).and_then(|w| hex(w.strip_prefix("authority=")?));
    match (state, to) {
        ("prepared", Some("sealed")) => {
            named == role && said("MOVE SEAL", from).last().is_some_and(|s| s.1.starts_with("OK"))
        }
        ("sealed", Some("staged")) => {
            let copied = said("MOVE STAGE", dest).last().is_some_and(|s| s.1.starts_with("OK"));
            let had = said("MOVE INFO", dest).last().and_then(|s| info(&s.1));
            let held =
                said("MOVE INFO", from).last().and_then(|s| info(&s.1)).is_none_or(|i| (i.0, i.1) == (SEALED, ID));
            copied && held && named == role
                || had.is_some_and(|(phase, by, durable, _)| (phase, by, durable) == (STAGED, ID, true))
        }
        ("staged", Some("committed")) => {
            let roles = said("MOVE ROLE", from);
            let served = said("MOVE INFO", from);
            let primaries = roles.iter().filter(|s| s.1.starts_with("ROLE p")).count();
            primaries > 0
                && roles.len() == 2
                && !roles.iter().any(|s| s.1.starts_with("ROLE m"))
                && served.len() == primaries
                && served.iter().all(|s| info(&s.1).is_some_and(|i| !i.3))
        }
        ("committed", None) => {
            let said = said("MOVE ACTIVATE", dest);
            said.last().is_some_and(|s| s.1.starts_with("OK") || s.1.contains("proof=missing"))
        }
        // Given up before the commit: a group refused the other's line of IDs, or the source has lost its seal.
        ("prepared" | "sealed" | "staged", None) => {
            let lost = said("MOVE INFO", from).last().and_then(|s| info(&s.1));
            log.iter().any(|l| l.2.contains("NO E_LINEAGE"))
                || named.is_some() && named != role
                || state == "sealed" && lost.is_some_and(|i| (i.0, i.1) != (SEALED, ID))
        }
        _ => false,
    }
}

#[test]
fn a_move_goes_on_only_by_what_was_answered() {
    each(
        |_| {
            let world = Arc::default();
            Worker { control: listen(&world), nodes: std::array::from_fn(|_| listen(&world)), world }
        },
        |w, i, rng| {
            let state = ["prepared", "sealed", "staged", "committed"][rng.below(4) as usize];
            let p = Placement::decode(&w.map(state)).unwrap();
            let all: Vec<String> = (0..rng.below(20)).map(object).collect();
            let had: Vec<&String> = all.iter().filter(|_| rng.chance(30)).collect();
            let bare = |o: &String| o.rsplit_once(':').unwrap().0.to_string() + ":-";
            let objects: Vec<_> = all.iter().map(|o| if had.contains(&o) { bare(o) } else { o.clone() }).collect();
            let have: Vec<_> = had.iter().map(|o| bare(o)).collect();
            let list = |o: &[String]| [&[o.len().to_string()], o].concat().join(" ");
            let info = |phase: u8| format!("INFO {phase} 0 {ID:016x} 6 20 5 1 0 0 0 {AUTHORITY} 0");
            let staged = state == "sealed" && rng.chance(50);
            let rules = vec![
                ("PLACEMENT CAS", "OK".into()),
                ("MOVE ROLE", format!("ROLE p 5 {AUTHORITY:x}")),
                ("MOVE HAVE", format!("HAVE {}", list(&have))),
                ("MOVE EXPORT", format!("OBJS {} 77 authority={AUTHORITY:x} {}", all.len(), list(&objects))),
                ("MOVE STAGE", "OK 3".into()),
                ("MOVE SEAL", "OK sealed".into()),
                ("MOVE INFO", info(if staged { STAGED } else { SEALED })),
                ("MOVE ACTIVATE", "OK active".into()),
                ("MOVE REFRESH", "OK 5".into()),
            ];
            let good = i % 8 == 0;
            // The requests of a step, in their order.
            let asks: &[&'static str] = match state {
                "prepared" => &["MOVE ROLE", "MOVE ROLE", "MOVE HAVE", "MOVE EXPORT", "MOVE STAGE", "MOVE SEAL"],
                "sealed" => {
                    &["MOVE ROLE", "MOVE ROLE", "MOVE INFO", "MOVE INFO", "MOVE HAVE", "MOVE EXPORT", "MOVE STAGE"]
                }
                "staged" => &["MOVE ROLE", "MOVE INFO", "MOVE ROLE", "MOVE INFO"],
                _ => &["MOVE ROLE", "MOVE ACTIVATE"],
            };
            let at = rng.below(asks.len() as u64) as usize;
            let mut b = damage(&rules.iter().find(|r| r.0 == asks[at]).unwrap().1, rng);
            // Silence there has it ask again a second later.
            if asks[at] == "MOVE STAGE" && b.iter().position(|b| *b == b'\n').is_none_or(|n| n == 0) {
                b = b"NO\n".to_vec();
            }
            let bad = if good {
                ("", 0, None)
            } else {
                (asks[at], asks[..at].iter().filter(|a| **a == asks[at]).count(), Some(b))
            };
            *w.world.lock().unwrap() =
                World { rules, bad, log: Vec::new(), standby: if rng.chance(50) { w.nodes[1] } else { 0 } };
            let from = vec![("c".into(), SocketAddrV4::new([127, 0, 0, 1].into(), w.control))];
            let mut d = Driver { chunk: 1 + rng.below(9) as usize, ..Driver::new(from, true) };
            let m = p.under_way.clone().unwrap();
            let next = match state {
                "prepared" => d.copy_and_seal(4, &p, &m),
                "sealed" => d.stage(4, &p, &m),
                "staged" => d.commit(4, &p, &m),
                _ => d.activate(4, &p, &m),
            };
            let log = std::mem::take(&mut w.world.lock().unwrap().log);
            let what = || format!("{state}: {log:#?}");
            let changes: Vec<_> = log.iter().filter(|l| l.0 == w.control).collect();
            assert!(changes.len() <= 1, "{}", what());
            let to = changes.first().map(|(_, line, _)| {
                let text = line.strip_prefix("PLACEMENT CAS 4 ").unwrap_or_else(|| panic!("{}", what()));
                Placement::decode(text).unwrap_or_else(|| panic!("{}", what())).under_way.map(|m| m.state)
            });
            if let Some(to) = to {
                assert!(allows(&log, &w.nodes, state, to), "{}", what());
            } else {
                assert!(matches!(next, Err(Later(_)) | Ok(Later(_))), "{}", what());
            }
            if good {
                let on = match state {
                    "prepared" => Some("sealed"),
                    "sealed" => Some("staged"),
                    "staged" => Some("committed"),
                    _ => None,
                };
                assert_eq!(to, Some(on), "{}", what());
            }
            // What the destination got is what the source said, whole and in its order.
            let of = |start: &'static str| log.iter().filter(move |l| l.1.starts_with(start));
            let given = of("MOVE EXPORT").next_back().map(|l| words(&l.2).into_iter().skip(5).collect::<Vec<_>>());
            let last = state == "sealed";
            let sent: Vec<&str> = of("MOVE STAGE").flat_map(|l| words(&l.1).into_iter().skip(11)).collect();
            if of("MOVE STAGE").next().is_some() {
                let mut given = given.unwrap();
                if !last {
                    let n = words(&of("MOVE EXPORT").next_back().unwrap().2)[4].parse().unwrap();
                    given.truncate(n);
                    given.retain(|o| !o.ends_with(":-"));
                }
                assert!(if last { sent == given } else { given.starts_with(&sent) }, "{}", what());
            }
        },
    );
}
