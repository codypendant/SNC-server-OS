//! SIGKILL at random moments while a child process runs Account ops: after every kill the
//! recovered state must hold every acknowledged write (spec "Correctness checker").

mod common;

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::time::Duration;

use common::{Rng, seed};
use snc_core::account::*;
use snc_core::testdir::{TestDir, leases, seg};
use snc_core::{ExecOptions, ObjectId, Shard, Status, init, recover};

const CHILD_ENV: &str = "SNC_CRASH_CHILD";

/// The child: runs until killed, writing to stderr (the test harness owns stdout). Before a batch it prints `I <id> <kind>` for each mutation it is
/// about to issue (kind `d` for a delete); after the commit, `A <id> <version> <balance> <kind>`
/// for each acknowledged one.
#[test]
fn crash_child() {
    let Ok(dir) = std::env::var(CHILD_ENV) else { return };
    let mut s = Shard::open_with(dir.as_ref(), &leases(), &seg(4 << 20)).unwrap();
    let mut rng = Rng(seed());
    let mut ids: Vec<ObjectId> = s.objects().map(|(id, _)| *id).collect();
    let out = std::io::stderr();
    loop {
        let mut plan = Vec::new();
        for _ in 0..1 + rng.below(40) {
            let target = (!ids.is_empty() && !rng.chance(10)).then(|| ids[rng.below(ids.len() as u64) as usize]);
            plan.push((target, rng.below(4), 1 + rng.below(100) as i64));
        }
        let mut o = out.lock();
        for (t, kind, _) in &plan {
            if let Some(id) = t {
                writeln!(o, "I {id} {}", if *kind == 1 { 'd' } else { 'm' }).unwrap();
            }
        }
        o.flush().unwrap();
        let pending: Vec<_> = plan
            .iter()
            .map(|&(t, kind, amount)| match (t, kind) {
                (None, _) => s.create(TYPE_ID, &create_args(amount, 1, b"e", b"n")),
                (Some(id), 0) => s.execute(id, OP_WITHDRAW, &amount_args(amount, 2), ExecOptions::default()),
                (Some(id), 1) => s.delete(id, ExecOptions::default()),
                (Some(id), _) => s.execute(id, OP_DEPOSIT, &amount_args(amount, 3), ExecOptions::default()),
            })
            .collect();
        s.commit();
        for (p, &(t, kind, amount)) in pending.into_iter().zip(&plan) {
            let r = s.ready(p).unwrap();
            if r.status != Status::Ok {
                continue;
            }
            let (bal, k) = match (t, kind) {
                (None, _) => (amount, 'c'),
                (_, 1) => (0, 'd'),
                _ => (balance(&r.result).0, 'm'),
            };
            writeln!(o, "A {} {} {bal} {k}", r.id, r.version).unwrap();
        }
        o.flush().unwrap();
        ids = s.objects().map(|(id, _)| *id).collect();
    }
}

#[derive(Default, Debug)]
struct Known {
    version: u64,
    balance: i64,
    deleted: bool,
    unacked: u64,
    unacked_deletes: u64,
}

#[test]
fn sigkill_never_loses_an_acknowledged_write() {
    let d = TestDir::new("crash");
    init(d.path(), &leases()).unwrap();
    let rounds: u64 = std::env::var("SNC_CRASH_ROUNDS").ok().and_then(|s| s.parse().ok()).unwrap_or(12);
    let mut rng = Rng(seed());
    let mut model: HashMap<ObjectId, Known> = HashMap::new();
    let mut acks = 0;
    for round in 0..rounds {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["crash_child", "--exact", "--nocapture", "--test-threads=1"])
            .env(CHILD_ENV, d.path())
            .env("SNC_SEED", (seed() ^ round).to_string())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let stderr = BufReader::new(child.stderr.take().unwrap());
        let (tx, rx) = std::sync::mpsc::channel();
        let reader = std::thread::spawn(move || {
            for line in stderr.lines() {
                let _ = tx.send(line.unwrap());
            }
        });
        let mut lines = Vec::new();
        while !lines.iter().any(|l: &String| l.starts_with("A ")) {
            lines.push(rx.recv_timeout(Duration::from_secs(60)).expect("child acknowledged nothing"));
        }
        std::thread::sleep(Duration::from_millis(rng.below(300)));
        child.kill().unwrap();
        child.wait().unwrap();
        reader.join().unwrap();
        lines.extend(rx.try_iter());
        for line in lines {
            match line.split(' ').collect::<Vec<_>>()[..] {
                ["I", id, kind] => {
                    let k = model.entry(id.parse().unwrap()).or_default();
                    k.unacked += 1;
                    k.unacked_deletes += (kind == "d") as u64;
                }
                ["A", id, version, bal, kind] if !kind.is_empty() => {
                    let k = model.entry(id.parse().unwrap()).or_default();
                    k.version = version.parse().unwrap();
                    k.balance = bal.parse().unwrap();
                    k.deleted = kind == "d";
                    if kind != "c" {
                        k.unacked -= 1;
                        k.unacked_deletes -= k.deleted as u64;
                    }
                    acks += 1;
                }
                _ => {} // a line cut by the kill
            }
        }
        let (got, _, _) = recover(d.path()).unwrap_or_else(|e| panic!("round {round}: recovery refused: {e:?}"));
        for (id, k) in &model {
            match got.get(id) {
                None => assert!(
                    k.version == 0 || k.deleted || k.unacked_deletes > 0,
                    "round {round}: acknowledged {id} lost: {k:?}"
                ),
                Some(o) => {
                    assert!(!k.deleted, "round {round}: acknowledged delete of {id} undone");
                    assert!(o.version >= k.version, "round {round}: {id} rolled back to {}: {k:?}", o.version);
                    if k.version != 0 {
                        assert!(
                            o.version <= k.version + k.unacked,
                            "round {round}: {id} at {} beyond issued: {k:?}",
                            o.version
                        );
                    }
                    if o.version == k.version {
                        assert_eq!(balance(&o.payload).0, k.balance, "round {round}: {id}");
                    }
                }
            }
        }
        model = got
            .iter()
            .map(|(id, o)| (*id, Known { version: o.version, balance: balance(&o.payload).0, ..Default::default() }))
            .collect();
    }
    assert!(acks >= rounds, "only {acks} acknowledgements in {rounds} rounds");
}
