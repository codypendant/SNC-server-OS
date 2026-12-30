//! The email index of one shard: no lookup is answered from a change that a crash can still undo (AFR-R-36).

mod common;

use std::collections::{BTreeMap, BTreeSet};

use common::{Rng, seed};
use snc_core::account::*;
use snc_core::testdir::{TestDir, leases};
use snc_core::{CkptConfig, Durability, ExecOptions, Intake, ObjectId, Shard, Status, init};

fn ids(result: &[u8]) -> BTreeSet<ObjectId> {
    let all: BTreeSet<_> = result.as_chunks::<16>().0.iter().map(|id| ObjectId::from_bytes(id)).collect();
    assert_eq!(all.len() * 16, result.len(), "an object twice");
    all
}

/// Random changes, commits and restarts. A lookup shows what is there now. It is answered at once exactly when the last
/// change of its key, or of an object that has or had it, is durable. After a restart it shows what the log kept.
#[test]
fn a_lookup_waits_for_exactly_what_it_reflects() {
    let d = TestDir::new("index-model");
    init(d.path(), &leases()).unwrap();
    let mut s = Shard::open(d.path(), &leases()).unwrap();
    let mut rng = Rng(seed());
    let keys = [vec![], b"k".to_vec(), b"ab".to_vec(), b"ba".to_vec(), vec![b'k'; 63], vec![b'k'; 64]];
    let mut key_of: BTreeMap<ObjectId, Vec<u8>> = BTreeMap::new();
    // The LSN of each key's last change, and what each LSN since the last restart left.
    let mut changed: BTreeMap<Vec<u8>, u64> = BTreeMap::new();
    let mut past = vec![(0, key_of.clone())];
    let (mut at_once, mut waited, mut lost) = (0, 0, 0);
    let applied = ExecOptions { durability: Durability::Applied, ..Default::default() };
    for step in 0..8_000 {
        let some = (!key_of.is_empty()).then(|| *key_of.keys().nth(rng.below(key_of.len() as u64) as usize).unwrap());
        let key = keys[rng.below(6) as usize].clone();
        let touched = match (rng.below(100), some) {
            (0..15, _) if key_of.len() < 40 => {
                let id = s.mint(|_, _| true);
                let _ = s.create_as(id, TYPE_ID, &create_args(0, 1, &key, b"n"));
                key_of.insert(id, key.clone());
                vec![key]
            }
            (15..30, Some(id)) => {
                let _ = s.execute(id, OP_SET_EMAIL, &set_email_args(1, &key), applied);
                vec![key_of.insert(id, key.clone()).unwrap(), key]
            }
            (30..40, Some(id)) => {
                let _ = s.delete(id, applied);
                vec![key_of.remove(&id).unwrap()]
            }
            (40..50, Some(id)) => {
                // Under the same key.
                let _ = s.execute(id, OP_SET_EMAIL, &set_email_args(2, &key_of[&id]), applied);
                vec![key_of[&id].clone()]
            }
            (50..56, _) => {
                s.commit();
                vec![]
            }
            (56, _) if step % 6 == 0 => {
                drop(s); // what was not committed is lost
                s = Shard::open(d.path(), &leases()).unwrap();
                let end = s.wal().unwrap().next_lsn() - 1;
                let kept = past.iter().rev().find(|p| p.0 <= end).unwrap();
                lost += past.last().unwrap().0 - kept.0;
                key_of = kept.1.clone();
                past = vec![(end, key_of.clone())];
                changed.clear();
                vec![]
            }
            _ => {
                let mut want = BTreeSet::new();
                if !key.is_empty() {
                    want.extend(key_of.iter().filter(|(_, k)| **k == key).map(|(id, _)| *id));
                }
                let durable = key.is_empty() || changed.get(&key).is_none_or(|&at| at <= s.durable_lsn());
                let p = s.lookup(EMAIL_INDEX, &key, 100, false);
                let r = match s.ready(p) {
                    Ok(r) => {
                        assert!(durable, "step {step}: answered too early");
                        at_once += 1;
                        r
                    }
                    Err(p) => {
                        assert!(!durable, "step {step}: waits for nothing");
                        waited += 1;
                        s.wait(p)
                    }
                };
                assert_eq!((r.status, ids(&r.result)), (Status::Ok, want), "step {step}");
                vec![]
            }
        };
        if !touched.is_empty() {
            let at = s.wal().unwrap().next_lsn() - 1;
            changed.extend(touched.into_iter().map(|k| (k, at)));
            past.push((at, key_of.clone()));
        }
    }
    eprintln!("{at_once} at once, {waited} waited, {lost} changes lost");
    assert!(at_once > 300 && waited > 300 && lost > 10);
    s.commit();
    assert_eq!(s.index_pending(), 0);
    assert_eq!((s.stats().waiters, s.stats().waiter_bytes), (0, 0));
}

#[test]
fn in_memory_nothing_is_pending_and_no_more_is_found_than_asked_for() {
    let mut s = Shard::in_memory(&leases(), 1, CkptConfig::default(), Intake::default()).unwrap().pop().unwrap();
    for key in [b"a", b"b"] {
        for _ in 0..3 {
            let made = s.create(TYPE_ID, &create_args(0, 1, b"a", b"n"));
            let id = s.wait(made).id;
            let _ = s.execute(id, OP_SET_EMAIL, &set_email_args(1, key), ExecOptions::default());
        }
    }
    assert_eq!(s.index_pending(), 0);
    for (key, max, n) in [(b"b", 2, 2), (b"b", 9, 3), (b"a", 9, 3)] {
        let found = s.lookup(EMAIL_INDEX, key, max, false);
        assert_eq!(ids(&s.wait(found).result).len(), n);
    }
}
