//! What a node and snc_ctl hear from the members of the control plane. The first member says something hostile, the
//! second what is right: whatever is no answer leaves the word to the second.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddrV4, TcpListener};
use std::sync::{Arc, Mutex};
use std::thread;

use crate::common::Rng;
use crate::placement::{Words, other};
use crate::{each, scar};
use snc_core::control::{Got, Members, ask_sync, change, get, init, lease_authority, sync};

/// Says each of `all` once, to one request after another.
#[derive(Clone)]
pub struct Parrot {
    pub at: SocketAddrV4,
    all: Arc<Mutex<VecDeque<Vec<u8>>>>,
}

impl Parrot {
    pub fn new() -> Parrot {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let p = Parrot { at: l.local_addr().unwrap().to_string().parse().unwrap(), all: Default::default() };
        let all = p.all.clone();
        thread::spawn(move || {
            for mut s in l.incoming().map(Result::unwrap) {
                let _ = BufReader::new(&s).read_line(&mut String::new());
                let _ = s.write_all(&all.lock().unwrap().pop_front().unwrap_or_default());
            }
        });
        p
    }

    pub fn says(&self, b: Vec<u8>) {
        *self.all.lock().unwrap() = [b].into();
    }
}

struct Worker {
    from: Members,
    two: [Parrot; 2],
}

/// The line that a reader has of some bytes: what comes before the first newline, and nothing without one.
fn line(b: &[u8]) -> Option<String> {
    Some(String::from_utf8_lossy(&b[..b.iter().position(|b| *b == b'\n')?]).into_owned())
}

fn damage(words: &mut Vec<String>, rng: &mut Rng) -> Vec<u8> {
    let at = rng.below(words.len().min(12) as u64) as usize;
    match rng.below(6) {
        0 => drop(words.remove(at)),
        1 => words.insert(at, words[at].clone()),
        2 | 3 => words[at] = other(&words[at], rng),
        _ => {}
    }
    let mut b = (words.join(" ") + "\n").into_bytes();
    match rng.below(8) {
        0 => b.truncate(rng.below(b.len() as u64) as usize),
        1 => {
            let end = b.len();
            scar(&mut b, (0, end), rng);
        }
        2 => b.extend(b"MAP more\n"),
        3 => b.insert(0, b'\n'),
        _ => {}
    }
    b
}

#[test]
fn replies() {
    each(
        |_| {
            let two = [Parrot::new(), Parrot::new()];
            Worker { from: two.iter().enumerate().map(|(i, p)| (format!("m{i}"), p.at)).collect(), two }
        },
        |w, _, rng| {
            let (bad, good) = (Words::base(rng), Words::base(rng));
            let [one, other] = &w.two;
            let map = |w: &Words| w.line().join(" ");
            let say = |start: &str, body: String, rng: &mut Rng| {
                let b = damage(&mut (start.to_string() + &body).split(' ').map(Into::into).collect(), rng);
                let l = line(&b);
                one.says(b);
                l
            };
            let valid = |text: &str| snc_core::placement::Placement::decode(text);
            match rng.below(5) {
                0 => {
                    let said = say("MAP ", map(&bad), rng);
                    other.says(format!("MAP {}\n", map(&good)).into());
                    let first = said.as_deref().and_then(|l| valid(l.strip_prefix("MAP ")?));
                    let Got::Map(p) = get(&w.from) else { panic!("{said:?}: nothing") };
                    assert!(*p == first.or_else(|| good.map()).unwrap(), "{said:?}: {p}");
                }
                1 => {
                    let n = rng.next() >> rng.below(64);
                    let said = say(&format!("STATE {n} "), map(&bad), rng);
                    other.says(format!("STATE 3 {}\n", map(&good)).into());
                    let found = sync(&w.from, ask_sync);
                    // A version makes it an answer, and then it must have a map.
                    let state = said.as_deref().and_then(|l| {
                        let l = l.strip_prefix("STATE ")?.trim_start();
                        let (n, body) = l.split_once(' ').unwrap_or((l, ""));
                        let digits = n.strip_prefix('+').unwrap_or(n);
                        let n = Some(digits).filter(|d| d.bytes().all(|c| c.is_ascii_digit()))?.parse::<u64>().ok()?;
                        Some((n, valid(body)))
                    });
                    match state {
                        None => assert!(found == Ok((3, good.map().unwrap())), "{said:?}: {found:?}"),
                        Some((_, None)) => assert!(found.is_err(), "{said:?}: {found:?}"),
                        Some((n, Some(p))) => assert!(found == Ok((n, p)), "{said:?}: {found:?}"),
                    }
                }
                // Asked once: a second time it could be done twice.
                2 => {
                    let said = say("OK", String::new(), rng);
                    other.says(b"NO version 9\n".to_vec());
                    let found = change(&w.from, 3, &good.map().unwrap());
                    assert_eq!(found, said.as_deref().unwrap_or("NO version 9"));
                }
                3 => {
                    let said = say("OK", String::new(), rng);
                    other.says(b"NO already initialised\n".to_vec());
                    let found = init(&w.from, &good.map().unwrap());
                    let over = said.as_deref().filter(|l| *l == "OK" || l.starts_with("NO already"));
                    assert_eq!(found, over.unwrap_or("NO already initialised"));
                }
                _ => {
                    let id = rng.next() >> rng.below(64);
                    let said = say("ID ", format!("{id:016x}"), rng);
                    other.says(b"ID 00000000000000ab\n".to_vec());
                    let first = said.as_deref().and_then(|l| {
                        let v = l.strip_prefix("ID ")?.trim();
                        let digits = v.strip_prefix('+').unwrap_or(v);
                        let digits = Some(digits).filter(|d| d.bytes().all(|c| c.is_ascii_hexdigit()))?;
                        u64::from_str_radix(digits, 16).ok().filter(|n| *n != 0)
                    });
                    assert_eq!(lease_authority(&w.from), Some(first.unwrap_or(0xab)), "{said:?}");
                }
            }
        },
    );
}
