//! A process killed, or given an error, at each step of its writes, one after the other: a first start, a start over what that left, and
//! checkpoints under writes. Every start is a process of its own, so no lock outlives a kill.
#![cfg(feature = "faults")]

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Command, Stdio};

use common::cxx::{Authority, cxx_bin};
use common::{Rng, copy, leftover, seed};
use snc_core::account::*;
use snc_core::lease::Leases;
use snc_core::testdir::{TestDir, free_ports, leases, seg};
use snc_core::{ExecOptions, Shard, Status};

const DIR: &str = "SNC_KILL_DIR";
const SHARDS: u16 = 2;

/// Prints each object it recovered (`O id version balance`), then `S`. With SNC_KILL_OPS it works on: `I id kind amount`
/// before an operation, `A id version balance` once it is acknowledged, `N` if refused; a deleted object has version 0.
#[test]
fn child() {
    let Ok(dir) = std::env::var(DIR) else { return };
    let leases = std::env::var("SNC_KILL_AUTHORITY").map_or_else(
        |_| leases(),
        |a| {
            let (id, at) = a.split_once(' ').unwrap();
            Leases::from_witnesses(u64::from_str_radix(id, 16).unwrap(), vec![at.parse().unwrap()])
        },
    );
    let shards = std::env::var("SNC_KILL_SHARDS").map_or(SHARDS, |s| s.parse().unwrap());
    let started = Shard::start(dir.as_ref(), &leases, &seg(4 << 20), shards, |_| {}, |_| Box::new(|| {}));
    let (mut ckpt, mut all) = started.unwrap_or_else(|e| panic!("refused: {e:?}"));
    println!(); // the test harness began the line
    for (id, o) in all.iter().flat_map(|s| s.objects()) {
        println!("O {id} {} {}", o.version, balance(&o.payload).0);
    }
    println!("S");
    if std::env::var("SNC_KILL_OPS").is_ok_and(|s| s == "delete") {
        for (_, s) in all.iter_mut().enumerate().filter(|(i, _)| *i != 2) {
            let ids: Vec<_> = s.objects().map(|(id, _)| *id).collect();
            let gone: Vec<_> = ids.iter().map(|id| s.delete(*id, ExecOptions::default())).collect();
            s.commit();
            gone.into_iter().for_each(|p| assert_eq!(s.wait(p).status, Status::Ok));
        }
        return;
    }
    let Some(ops) = std::env::var("SNC_KILL_OPS").ok().and_then(|s| s.parse::<u64>().ok()) else { return };
    if ops == 0 {
        // Enough objects that a walk takes several turns.
        for s in &mut all {
            let made: Vec<_> = (0..400).map(|_| s.create(TYPE_ID, &create_args(0, 1, b"e", b"n"))).collect();
            s.commit();
            for p in made {
                println!("A {} 1 0", s.wait(p).id);
            }
        }
        return;
    }
    let mut rng = Rng(ops);
    let mut op = |s: &mut Shard| {
        let ids: Vec<_> = s.objects().map(|(id, _)| *id).collect();
        let (kind, amount) = (rng.below(4), 1 + rng.below(100) as i64);
        let (p, id) = if ids.is_empty() || kind == 0 {
            println!("I new 0 0");
            (s.create(TYPE_ID, &create_args(0, 1, b"e", b"n")), None)
        } else {
            let id = ids[rng.below(ids.len() as u64) as usize];
            println!("I {id} {kind} {amount}");
            let opts = ExecOptions::default();
            let p = match kind {
                1 => s.delete(id, opts),
                _ => s.execute(id, OP_DEPOSIT, &amount_args(amount, 1), opts),
            };
            (p, Some(id))
        };
        let r = s.wait(p);
        if r.status != Status::Ok {
            return println!("N"); // a balance is left, so no delete
        }
        match (id, kind) {
            (Some(id), 1) => println!("A {id} 0 0"),
            (None, _) => println!("A {} {} 0", r.id, r.version),
            _ => println!("A {} {} {}", r.id, r.version, balance(&r.result).0),
        }
    };
    for _ in 0..2 {
        (0..6).for_each(|i| {
            let n = all.len();
            op(&mut all[i % n])
        });
        ckpt.take(|at, done| {
            all.iter_mut().for_each(|s| s.begin_checkpoint(at, done.clone()));
            drop(done);
            while all.iter().any(Shard::checkpointing) {
                for s in &mut all {
                    op(s);
                    s.step_checkpoint();
                }
            }
        });
    }
}

/// What it printed, where it was killed, or nothing if it ended by itself.
fn run(dir: &Path, fault: &str, ops: Option<u64>) -> (String, Option<String>) {
    let mut c = child_on(dir, fault);
    if let Some(o) = ops {
        c.env("SNC_KILL_OPS", o.to_string());
    }
    ended(c)
}

fn child_on(dir: &Path, fault: &str) -> Command {
    let mut c = Command::new(std::env::current_exe().unwrap());
    c.args(["child", "--exact", "--nocapture", "--test-threads=1"]).env(DIR, dir).env("SNC_FAULT", fault);
    c
}

/// `run` with another number of shards; `ops` "": none.
fn on(dir: &Path, shards: u16, fault: &str, ops: &str) -> (String, Option<String>) {
    let mut c = child_on(dir, fault);
    c.env("SNC_KILL_SHARDS", shards.to_string()).env("SNC_KILL_OPS", ops);
    ended(c)
}

fn ended(mut c: Command) -> (String, Option<String>) {
    let out = c.output().unwrap();
    let (said, log) = (String::from_utf8(out.stdout).unwrap(), String::from_utf8_lossy(&out.stderr).into_owned());
    let point = log.split("fault injected: ").nth(1).map(|r| r.split(' ').next().unwrap().into());
    // A failed step ends the process as a kill does, but an old checkpoint that stays harms nobody.
    let fine = out.status.success() == point.is_none() || matches!(point.as_deref(), Some("ckpt-remove" | "reclaim"));
    assert!(fine, "{c:?}: {log}");
    (said, point)
}

type State = BTreeMap<String, (u64, i64)>;

fn object(line: &str) -> (String, (u64, i64)) {
    let f: Vec<_> = line.split(' ').collect();
    (f[1].into(), (f[2].parse().unwrap(), f[3].parse().unwrap()))
}

#[test]
fn a_kill_or_an_error_at_any_step_of_a_checkpoint_loses_nothing() {
    let d = TestDir::new("ckptkill");
    let mut points = BTreeSet::new();
    // What was acknowledged, and the operation that may or may not have reached the log.
    let (mut acked, mut open): (State, Option<String>) = Default::default();
    acked.extend(run(d.path(), "", Some(0)).0.lines().filter(|l| l.starts_with("A ")).map(object));
    for how in [":kill", ""] {
        for n in 1.. {
            let (said, point) = run(d.path(), &format!("any:{n}{how}"), Some(seed() ^ n));
            if said.lines().any(|l| l == "S") {
                let found: State = said.lines().filter(|l| l.starts_with("O ")).map(object).collect();
                if found != acked {
                    let f: Vec<_> = open
                        .as_deref()
                        .unwrap_or_else(|| panic!("{n}: not what was acknowledged"))
                        .split(' ')
                        .collect();
                    let amount: i64 = f[3].parse().unwrap();
                    let was = acked.get(f[1]).copied();
                    match (f[1], f[2]) {
                        ("new", _) => {
                            let id = found.keys().find(|id| !acked.contains_key(*id)).unwrap();
                            acked.insert(id.clone(), (1, amount));
                        }
                        (id, "1") => drop(acked.remove(id)),
                        (id, _) => drop(acked.insert(id.into(), (was.unwrap().0 + 1, was.unwrap().1 + amount))),
                    }
                    assert_eq!(found, acked, "{n}: {open:?}");
                }
                open = None;
            }
            for l in said.lines() {
                match l.split(' ').next() {
                    Some("I") => open = Some(l.into()),
                    Some("N") => open = None,
                    Some("A") => {
                        let (id, o) = object(l);
                        if o.0 == 0 {
                            acked.remove(&id)
                        } else {
                            acked.insert(id, o)
                        };
                        open = None;
                    }
                    _ => {}
                }
            }
            match point {
                Some(p) => points.insert(p),
                None => break,
            };
        }
    }
    for p in [
        "part-create",
        "part-write",
        "part-sync",
        "file-write",
        "file-rename",
        "sync-dir",
        "sb-write",
        "ckpt-remove",
        "reclaim",
    ] {
        assert!(points.contains(p), "{p} not among {points:?}");
    }
    assert_eq!(std::fs::read_dir(d.path().join("ckpt")).unwrap().count(), 1);
}

#[test]
fn a_kill_while_leftover_streams_are_removed_does_not_stop_the_next_start() {
    let (base, d) = (TestDir::new("leftkill-base"), TestDir::new("leftkill"));
    for ops in 0..4 {
        run(base.path(), "", Some(ops));
    }
    let want = run(base.path(), "", None).0;
    let objects = |said: &str| said.lines().filter(|l| l.starts_with("O ")).map(object).collect::<State>();
    for n in 1.. {
        copy(base.path(), d.path());
        leftover(base.path(), d.path(), 2);
        leftover(base.path(), d.path(), 3);
        // Cut short twice.
        let killed = run(d.path(), &format!("stream-remove:{n}:kill"), None).1.is_some();
        run(d.path(), "stream-remove:2:kill", None);
        assert_eq!(objects(&run(d.path(), "", None).0), objects(&want), "{n}");
        assert_eq!(std::fs::read_dir(d.path().join("wal")).unwrap().count(), 2);
        if !killed {
            assert!(n > 8);
            break;
        }
    }
}

/// Killed at each step of a change of the number of shards, and at a step of the start after it, which wants the old
/// number or the new one: every start that ends has everything.
#[test]
fn a_change_of_the_shard_count_killed_at_any_step_loses_nothing() {
    let objects = |said: &str| said.lines().filter(|l| l.starts_with("O ")).map(object).collect::<State>();
    let change = |from: u16, to: u16| {
        let (base, d) = (TestDir::new("reshardkill-base"), TestDir::new("reshardkill"));
        on(base.path(), from, "", "0");
        on(base.path(), from, "", "1");
        let want = objects(&on(base.path(), from, "", "").0);
        let mut points = BTreeSet::new();
        for n in 1.. {
            copy(base.path(), d.path());
            let Some(point) = on(d.path(), to, &format!("any:{n}:kill"), "").1 else { break };
            points.insert(point);
            let then = if n % 2 == 0 { from } else { to };
            on(d.path(), then, &format!("any:{}:kill", 1 + n * 7 % 40), "");
            for shards in [then, from + to - then] {
                assert_eq!(objects(&on(d.path(), shards, "", "").0), want, "{from} to {to}, {n}, then {shards}");
                assert_eq!(std::fs::read_dir(d.path().join("wal")).unwrap().count(), shards.into());
            }
        }
        assert!(points.contains("sb-write") && points.contains("stream-remove") == (to < from), "{points:?}");
    };
    std::thread::scope(|t| {
        for (from, to) in [(1, 2), (2, 1), (2, 4), (4, 2)] {
            t.spawn(move || change(from, to));
        }
    });
}

/// Objects that left stream 2 are deleted in others, while a cut has kept that stream's old segments. A start cut short
/// may put an all-zero file in place of its newest segment. Then it goes, cut short as well: nothing comes back.
#[test]
fn what_was_deleted_after_a_cut_change_does_not_stop_a_later_one() {
    let objects = |said: &str| said.lines().filter(|l| l.starts_with("O ")).map(object).collect::<State>();
    let (base, d, then) = (TestDir::new("movedel-base"), TestDir::new("movedel"), TestDir::new("movedel-then"));
    let (d, then) = (d.path(), then.path());
    on(base.path(), 3, "", "0");
    assert!(on(base.path(), 4, "reclaim:3:kill", "").1.is_some());
    on(base.path(), 4, "", "delete");
    copy(base.path(), then);
    let want = objects(&on(then, 4, "", "").0);
    assert!(!want.is_empty());
    let cut = |plain: &str, to: u16, fault: &str| {
        copy(base.path(), d);
        if !plain.is_empty() {
            assert!(on(d, 4, plain, "").1.is_some(), "{plain}");
        }
        let (said, point) = on(d, to, fault, "");
        for shards in point.iter().flat_map(|_| [1 + to % 4, 4, to]) {
            copy(d, then);
            assert_eq!(objects(&on(then, shards, "", "").0), want, "{plain}, {to}, {fault}, then {shards}");
        }
        (said, point)
    };
    let points: Vec<_> = (1..).map_while(|n| cut("", 1, &format!("any:{n}:kill")).1).collect();
    assert!(["reclaim", "stream-remove"].iter().all(|p| points.iter().any(|q| q == p)), "{points:?}");
    // A power cut may keep any removal that is not synced, and rule L refuses a gap.
    // Seen in one run and one thread: `points` is of many runs, and the next segment is made at the same time.
    let traced = cut("", 1, "trace").0;
    let steps: Vec<_> = traced.lines().filter_map(|l| l.split_once("step ")?.1.split_once(' ')).collect();
    let mut reclaimed = steps.iter().enumerate().filter(|(_, s)| s.1 == "reclaim").peekable();
    assert!(reclaimed.peek().is_some(), "{steps:?}");
    for (i, (who, _)) in reclaimed {
        assert_eq!(steps[i + 1..].iter().find(|s| s.0 == *who).map(|s| s.1), Some("sync-dir"), "{steps:?}");
    }
    for plain in ["rename:3:kill", "dir-sync:3:kill", "header-write:3:kill", "header-write:3", "header-sync:3:kill"] {
        for to in [1, 2] {
            assert_eq!(cut(plain, to, "stream-remove:1:kill").1.as_deref(), Some("stream-remove"), "{plain}, {to}");
        }
    }
    // Nothing of it may stay unseen.
    assert!(!cut("", 1, "reclaim:1").0.lines().any(|l| l == "S"));
}

/// All steps of the second start for one of the first in `SNC_KILL_STRIDE` (default 5).
#[test]
fn a_first_start_killed_twice_at_any_step_starts() {
    let stride: u64 = std::env::var("SNC_KILL_STRIDE").ok().and_then(|s| s.parse().ok()).unwrap_or(5);
    let one = |n: u64| {
        let mut killed = true;
        // 0: not killed again.
        for m in (0..).filter(|m| *m == 0 || (m + n).is_multiple_of(stride)) {
            let d = TestDir::new("firstkill");
            killed = run(d.path(), &format!("any:{n}:kill"), None).1.is_some();
            let again = m == 0 || run(d.path(), &format!("any:{m}:kill"), None).1.is_some();
            let (said, _) = run(d.path(), "", None);
            assert!(said.lines().any(|l| l == "S"), "{n} then {m}");
            if !again {
                break;
            }
        }
        killed
    };
    std::thread::scope(|t| {
        for lane in 1..=4 {
            t.spawn(move || (lane..).step_by(4).take_while(|&n| one(n)).count());
        }
    });
}

/// Either C++ goes on, or it refuses and Rust still does. It wants all four superblock copies before it takes a first
/// lease block (AD-2), and of generation 1 alone there are two; nobody was served by then.
#[test]
#[ignore = "needs SNC_CXX_SERVER"]
fn the_cxx_engine_goes_on_from_a_killed_first_start_or_rust_still_does() {
    let (cxx, w) = (cxx_bin(), TestDir::new("firstkill-w"));
    std::fs::create_dir_all(w.path()).unwrap();
    let auth = Authority::start(&cxx, &w.path().join("state"));
    let rust = |dir: &Path, fault: &str| {
        let mut c = child_on(dir, fault);
        c.env("SNC_KILL_AUTHORITY", format!("{} 127.0.0.1:{}", auth.id, auth.port));
        ended(c)
    };
    let (mut started, mut refused) = (0, 0);
    for n in 1.. {
        let d = TestDir::new("firstkill-cxx");
        if rust(d.path(), &format!("any:{n}:kill")).1.is_none() {
            break;
        }
        let mut c = Command::new(&cxx)
            .args(["--shards", "2", "--port", &free_ports(2).to_string(), "--lease-authority", &auth.id])
            .args(["--leases", &format!("127.0.0.1:{}", auth.port), "--data-dir"])
            .arg(d.path())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let up = BufReader::new(c.stdout.take().unwrap()).lines().any(|l| l.unwrap().starts_with("space uuid "));
        let _ = c.kill();
        c.wait().unwrap();
        *(if up { &mut started } else { &mut refused }) += 1;
        assert!(rust(d.path(), "").0.lines().any(|l| l == "S"), "{n}, C++ started: {up}");
    }
    assert!(started > 10 && refused > 10, "{started} {refused}");
}
