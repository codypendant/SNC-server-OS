//! Transfers between shards (docs/TRANSFERS.md), step by step: this file moves the follow-ups, so a crash can come
//! between any two steps, and each shard's log becomes durable by itself.

mod common;

use std::collections::BTreeMap;
use std::os::unix::fs::FileExt;
use std::process::Command;
use std::sync::atomic::Ordering;

use common::{Rng, seed};
use snc_core::account::*;
use snc_core::testdir::{TestDir, leases};
use snc_core::wal::{self, BLOCK};
use snc_core::{
    Admission, Config, Durability, ExecOptions, Intake, IntakeGauges, ObjectId, Parcel, Reply, Seq, Shard, Status,
    owner, recover,
};

const APPLIED: ExecOptions =
    ExecOptions { expected_version: 0, durability: Durability::Applied, allow_undurable: true, session: None };

struct Node<'a> {
    dir: &'a TestDir,
    intake: Intake,
    admission: Admission,
    shards: Vec<Shard>,
    /// Under way from one shard to another.
    rings: BTreeMap<(usize, usize), Vec<Parcel>>,
}

impl<'a> Node<'a> {
    fn start(dir: &'a TestDir, shards: u16) -> Node<'a> {
        Self::start_with(dir, shards, Intake::default())
    }

    fn start_with(dir: &'a TestDir, shards: u16, intake: Intake) -> Node<'a> {
        Self::start_as(dir, shards, intake, Admission::default())
    }

    fn start_as(dir: &'a TestDir, shards: u16, intake: Intake, admission: Admission) -> Node<'a> {
        let cfg = Config { segment_bytes: 5 << 20, intake, admission, ..Config::default() };
        let (_, shards) = Shard::start(dir.path(), &leases(), &cfg, shards, |_| {}, |_| Box::new(|| {})).unwrap();
        Node { dir, intake, admission, shards, rings: BTreeMap::new() }
    }

    /// What is not durable is gone, and what was under way. How far each log reached.
    fn crash(&mut self, shards: u16) -> Vec<u64> {
        let uuid = self.shards[0].space_uuid();
        self.shards.clear();
        let (_, ends, sb) = recover(self.dir.path()).unwrap();
        assert_eq!(sb.uuid, uuid);
        *self = Node::start_as(self.dir, shards, self.intake, self.admission);
        ends.iter().map(|e| e.next_lsn - 1).collect()
    }

    fn at(&mut self, id: ObjectId) -> &mut Shard {
        let s = owner(id, self.shards.len() as u16);
        &mut self.shards[usize::from(s)]
    }

    fn create(&mut self, balance: i64, shard: usize) -> ObjectId {
        let p = self.shards[shard].create(TYPE_ID, &create_args(balance, 1, b"", b""));
        self.shards[shard].wait(p).id
    }

    /// The answer, without waiting for the log, and the LSN of the change.
    fn exec(&mut self, id: ObjectId, op: u32, args: &[u8]) -> (Reply, u64) {
        let s = self.at(id);
        let p = s.execute(id, op, args, APPLIED);
        (s.ready(p).unwrap(), s.wal().map_or(0, |w| w.next_lsn() - 1))
    }

    fn transfer(&mut self, from: ObjectId, to: ObjectId, amount: i64) -> Status {
        self.exec(from, OP_TRANSFER, &transfer_args(to, amount, 7)).0.status
    }

    fn send(&mut self, from: usize) {
        for to in (0..self.shards.len()).filter(|&to| to != from) {
            let p = self.shards[from].parcel(to as u16);
            self.rings.entry((from, to)).or_default().extend((!p.is_empty()).then_some(p));
        }
    }

    /// At most `n` parcels from one shard arrive at another. How many follow-ups were in them.
    fn arrive(&mut self, from: usize, to: usize, n: usize) -> usize {
        let ring = self.rings.entry((from, to)).or_default();
        let all: Vec<_> = ring.drain(..n.min(ring.len())).collect();
        let items = all.iter().map(|p| p.items.len()).sum();
        all.into_iter().for_each(|p| self.shards[to].arrive(from as u16, p));
        items
    }

    /// What `from` has for `to` arrives and runs.
    fn deliver(&mut self, from: usize, to: usize) -> usize {
        self.send(from);
        let items = self.arrive(from, to, usize::MAX);
        self.shards[to].run_follow_ups();
        items
    }

    fn settle(&mut self) {
        loop {
            let mut did = false;
            for s in 0..self.shards.len() {
                did |= self.shards[s].run_follow_ups();
                self.shards[s].commit();
                self.send(s);
                did |= self.rings.values().any(|r| !r.is_empty());
                did |= self.shards[s].intake_gauges().intake_staged_now != 0; // the log was full, and is not now
                for to in 0..self.shards.len() {
                    self.arrive(s, to, usize::MAX);
                }
            }
            if !did {
                return;
            }
        }
    }

    /// None: there is no such account.
    fn balance(&mut self, id: ObjectId) -> Option<i64> {
        let r = self.exec(id, OP_GET, &[]).0;
        (r.status == Status::Ok).then(|| {
            assert_eq!(r.result[36..40], [0; 4], "{id} has something unfinished");
            balance(&r.result).0
        })
    }

    /// How many follow-ups there are stays within the limits, and nobody's log is filled by them.
    fn check_limits(&self) {
        let others = self.shards.len() as u64 - 1;
        for s in &self.shards {
            let g = s.intake_gauges();
            assert!(self.intake.window == 0 || g.intake_window_outstanding <= self.intake.window * others, "{g:?}");
            assert!(s.wal().unwrap().active_bytes() as u64 <= g.intake_wal_cap_bytes, "{g:?}");
            // An account has 64 debits and, here, never as many credits open: what a start sends at once for one.
            assert!(g.intake_exchanges_live < self.intake.budget + 200, "{g:?}");
        }
    }

    /// Nothing is under way, and every shard knows.
    fn check_quiet(&self) {
        let sum = |f: fn(&IntakeGauges) -> u64| self.shards.iter().map(|s| f(&s.intake_gauges())).sum::<u64>();
        let under_way = |g: &IntakeGauges| {
            g.emits_now + g.intake_exchanges_live + g.intake_window_outstanding + g.intake_staged_now
        };
        assert_eq!(sum(under_way), 0);
        assert_eq!(sum(|g| g.intake_exchanges_started), sum(|g| g.intake_exchanges_ended));
    }

    fn open(&self) -> usize {
        let accounts = self.shards.iter().flat_map(Shard::objects).filter(|(_, o)| o.type_id == TYPE_ID);
        accounts.map(|(_, o)| (o.payload.len() - PAYLOAD_LEN) / 32).sum()
    }
}

#[derive(Clone, Copy, Debug)]
enum Change {
    Transfer(ObjectId, ObjectId, i64),
    Deposit(ObjectId, i64),
    Delete(ObjectId),
}

/// Random transfers, deposits and deletes while messages arrive, logs are synced and crashes come in any order. When
/// all is settled, exactly the changes that a log kept show, each once: paid if the recipient is there, else refunded.
fn random_steps(shards: u16, rounds: usize, rng: &mut Rng) -> [u64; 6] {
    let d = TestDir::new("transfers");
    let mut n = Node::start(&d, shards);
    let mut shards = usize::from(shards);
    let mut accounts: BTreeMap<ObjectId, i64> = BTreeMap::new();
    let [mut crashes, mut lost, mut refunded, mut paid, mut resumed, mut deleted] = [0; 6];
    // It takes no more: every transfer there is refunded.
    let full = n.create(i64::MAX, 0);
    for _ in 0..rounds {
        // Half of them start empty and only receive, so one that could be deleted was never paid.
        while accounts.len() < 12 {
            let s = rng.below(shards as u64) as usize;
            let balance = if accounts.len().is_multiple_of(2) { 0 } else { 500 };
            accounts.insert(n.create(balance, s), balance);
        }
        let ids: Vec<_> = accounts.keys().copied().collect();
        let mut done: Vec<(usize, u64, Change)> = Vec::new();
        for _ in 0..rng.below(120) {
            let any = |rng: &mut Rng| ids[rng.below(ids.len() as u64) as usize];
            let (a, b) = (rng.below(shards as u64) as usize, rng.below(shards as u64) as usize);
            match rng.below(100) {
                0..30 => {
                    let from = any(rng);
                    if accounts[&from] == 0 {
                        continue;
                    }
                    let to = match rng.below(12) {
                        0 => full,
                        1 => ObjectId::new(3, rng.below(9)),
                        _ => any(rng),
                    };
                    let amount = 1 + rng.below(60) as i64;
                    let (r, lsn) = n.exec(from, OP_TRANSFER, &transfer_args(to, amount, 7));
                    if r.status == Status::Ok {
                        let at = owner(from, shards as u16).into();
                        done.push((at, lsn, Change::Transfer(from, to, amount)));
                    }
                }
                30..34 => {
                    let id = any(rng);
                    let (r, lsn) = n.exec(id, OP_DEPOSIT, &amount_args(50, 7));
                    if r.status == Status::Ok {
                        done.push((owner(id, shards as u16).into(), lsn, Change::Deposit(id, 50)));
                    }
                }
                34..40 => {
                    let id = any(rng);
                    let at = usize::from(owner(id, shards as u16));
                    if accounts[&id] != 0 {
                        continue;
                    }
                    let s = n.at(id);
                    let p = s.delete(id, APPLIED);
                    if s.ready(p).unwrap().status == Status::Ok {
                        let lsn = s.wal().unwrap().next_lsn() - 1;
                        done.push((at, lsn, Change::Delete(id)));
                    }
                }
                40..60 => n.send(a),
                60..80 => drop(n.arrive(a, b, 1 + rng.below(4) as usize)),
                80..90 => drop(n.shards[a].run_follow_ups()),
                _ => {
                    n.shards[a].commit();
                }
            }
            n.check_limits();
        }
        if rng.below(4) != 0 {
            let now = [shards, shards, 1 + rng.below(4) as usize][rng.below(3) as usize];
            // At the least room a log has for one request or follow-up at a time.
            let one_of = |rng: &mut Rng, all: [u64; 4]| all[rng.below(4) as usize];
            n.intake = Intake {
                on: true,
                window: one_of(rng, [0, 1, 3, 64]),
                budget: one_of(rng, [1, 5, 40, 1024]),
                ..Intake::default()
            };
            n.admission.wal_buffer_bytes = one_of(rng, [1, 1 << 20, 1 << 20, 1 << 20]);
            let ends = n.crash(now as u16);
            crashes += 1;
            let before = done.len();
            done.retain(|&(s, lsn, _)| lsn <= ends[s]);
            lost += (before - done.len()) as u64;
            shards = now;
            resumed += n.open() as u64;
        }
        for &(_, _, c) in &done {
            if let Change::Delete(id) = c {
                accounts.remove(&id);
                deleted += 1;
            }
        }
        for &(_, _, c) in &done {
            match c {
                Change::Deposit(id, amount) => {
                    accounts.entry(id).and_modify(|b| *b += amount);
                }
                Change::Transfer(from, to, amount) => {
                    let to = if accounts.contains_key(&to) { to } else { from };
                    *if to == from { &mut refunded } else { &mut paid } += 1;
                    accounts.entry(from).and_modify(|b| *b -= amount);
                    accounts.entry(to).and_modify(|b| *b += amount);
                }
                Change::Delete(_) => {}
            }
        }
        n.settle();
        n.check_quiet();
        for id in ids {
            assert_eq!(n.balance(id), accounts.get(&id).copied(), "{id} after {done:?}");
        }
        // Some are taken out of the game.
        accounts.retain(|&id, &mut balance| {
            let stays = balance > 0 && rng.below(3) != 0;
            if balance > 0 && !stays {
                n.exec(id, OP_WITHDRAW, &amount_args(balance, 7));
            }
            stays
        });
        for s in &mut n.shards {
            s.commit();
        }
        assert_eq!(n.balance(full), Some(i64::MAX));
        assert_eq!(n.open(), 0);
        let held: usize = n.shards.iter().flat_map(Shard::objects).map(|(_, o)| o.payload.len()).sum();
        assert_eq!(n.shards.iter().map(|s| s.stats().payload_bytes).sum::<u64>(), held as u64);
    }
    [crashes, lost, refunded, paid, resumed, deleted]
}

#[test]
fn a_transfer_is_paid_once_or_refunded_whatever_step_a_crash_follows() {
    let mut rng = Rng(seed());
    let mut all = [0; 6];
    for shards in [1, 2, 4] {
        let seen = random_steps(shards, 150, &mut rng);
        (0..6).for_each(|i| all[i] += seen[i]);
    }
    eprintln!("crashes, lost, refunded, paid, resumed, deleted: {all:?}");
    assert!(all.iter().zip([200, 500, 300, 1500, 300, 60]).all(|(&n, least)| n >= least), "{all:?}");
}

/// X-21: the recipient's delete is not durable when the transfer finds it gone. The refund may leave only after it.
#[test]
fn a_refund_waits_until_the_delete_is_durable() {
    for crash in [true, false] {
        let d = TestDir::new("transfer-x21");
        let mut n = Node::start(&d, 2);
        let (a, b) = (n.create(1000, 0), n.create(0, 1));
        let p = n.shards[1].delete(b, APPLIED);
        assert_eq!(n.shards[1].ready(p).unwrap().status, Status::Ok);
        assert_eq!(n.transfer(a, b, 100), Status::Ok);
        n.shards[0].commit();
        assert_eq!(n.deliver(0, 1), 1);
        assert_eq!(n.deliver(1, 0), 0, "the refund left before the delete was durable");
        if crash {
            n.crash(2);
        }
        n.settle();
        let want = if crash { (Some(900), Some(100)) } else { (Some(1000), None) };
        assert_eq!((n.balance(a), n.balance(b)), want);
    }
}

/// After a start an account sends again what it has open: together with a transfer it took since, so not before that
/// one is durable.
#[test]
fn what_is_sent_again_waits_for_newer_transfers() {
    let d = TestDir::new("transfer-again");
    let mut n = Node::start(&d, 2);
    let (a, b) = (n.create(1000, 0), n.create(0, 1));
    assert_eq!(n.transfer(a, b, 100), Status::Ok);
    n.shards[0].commit();
    n.crash(2);
    assert_eq!(n.transfer(a, b, 10), Status::Ok);
    assert!(n.shards[0].run_follow_ups());
    assert_eq!(n.deliver(0, 1), 0, "a transfer left before it was durable");
    n.crash(2);
    n.settle();
    assert_eq!((n.balance(a), n.balance(b)), (Some(900), Some(100)));
}

/// The limits: 64 debits under way from one account, and 1,024 entries in one. At the second a credit is sent again
/// until there is room.
#[test]
fn a_full_account_refuses_or_asks_again() {
    let d = TestDir::new("transfer-limits");
    let mut n = Node::start_with(&d, 2, Intake { on: false, window: 0, budget: 0, from_links: 0 });
    let to = n.create(1000, 1);
    let from: Vec<_> = (0..17).map(|_| n.create(1000, 0)).collect();
    for (i, &a) in from.iter().enumerate() {
        for _ in 0..64 {
            assert_eq!(n.transfer(a, to, 1), Status::Ok);
        }
        let r = n.exec(a, OP_TRANSFER, &transfer_args(to, 1, 7)).0;
        assert_eq!((r.status, r.app_code), (Status::App, APP_BUSY));
        assert_eq!(n.exec(a, OP_WITHDRAW, &amount_args(936, 7)).0.status, Status::Ok);
        let p = n.shards[0].delete(a, APPLIED);
        assert_eq!(n.shards[0].ready(p).unwrap().app_code, APP_NOT_EMPTY);
        // Each sender's credits arrive, and no answer leaves.
        n.shards[0].commit();
        assert_eq!(n.deliver(0, 1), 64);
        assert_eq!(n.open(), 64 * (i + 1) + 64 * (i + 1).min(16));
    }
    assert_eq!(n.transfer(to, from[0], 1), Status::TooLarge);
    assert_eq!(n.exec(to, OP_GET_BALANCE, &[]).0.result[..8], 2024i64.to_le_bytes());
    let end = n.shards[1].wal().unwrap().next_lsn();
    n.shards[1].commit();
    assert!(n.shards[1].wal().unwrap().next_lsn() == end);
    n.crash(2);
    assert_eq!(n.open(), 64 * 17 + 1024);
    n.settle();
    assert_eq!(n.balance(to), Some(1000 + 64 * 17));
    assert!(from.iter().all(|&a| n.balance(a) == Some(0)));
}

/// A balance that a refund may still raise takes no more than leaves room for it.
#[test]
fn a_refund_always_has_room() {
    let d = TestDir::new("transfer-room");
    let mut n = Node::start(&d, 2);
    let (a, near, c) = (n.create(i64::MAX, 0), n.create(100, 0), n.create(100, 1));
    let nobody = (0..).map(|i| ObjectId::new(3, i)).find(|&id| owner(id, 2) == 1).unwrap();
    assert_eq!(n.transfer(a, nobody, 100), Status::Ok);
    let r = n.exec(a, OP_DEPOSIT, &amount_args(1, 7)).0;
    assert_eq!((r.status, r.app_code), (Status::App, APP_OVERFLOW));
    let r = n.exec(near, OP_TRANSFER, &transfer_args(a, 1, 7)).0;
    assert_eq!((r.status, r.app_code), (Status::App, APP_OVERFLOW));
    assert_eq!(n.transfer(c, a, 1), Status::Ok);
    n.settle();
    assert_eq!([a, near, c].map(|id| n.balance(id)), [Some(i64::MAX), Some(100), Some(100)]);
}

/// The last message is lost and the source deleted: nobody is left to answer the recipient, which must not keep the
/// entry for good.
#[test]
fn an_entry_ends_with_its_source() {
    let d = TestDir::new("transfer-source");
    let mut n = Node::start(&d, 2);
    let (a, b) = (n.create(5, 0), n.create(0, 1));
    assert_eq!(n.transfer(a, b, 5), Status::Ok);
    for (from, to) in [(0, 1), (1, 0)] {
        n.shards[from].commit();
        assert_eq!(n.deliver(from, to), 1);
    }
    let p = n.shards[0].delete(a, APPLIED);
    assert_eq!(n.shards[0].ready(p).unwrap().status, Status::Ok);
    n.shards[0].commit();
    n.crash(2);
    assert_eq!(n.open(), 1);
    n.settle();
    assert_eq!((n.balance(a), n.balance(b)), (None, Some(5)));
}

/// The source is deleted as early as it can be, and both shards lose what is not durable after any step, twice. It is
/// never gone while its transfer can still be refused or lost.
#[test]
fn a_source_is_not_deleted_before_its_transfer_is_settled() {
    let step = |n: &mut Node, a: ObjectId, k: usize| {
        match k % 8 {
            0 => _ = n.shards[0].commit(),
            1 | 5 => n.send(0),
            2 | 6 => _ = n.arrive(0, 1, 1),
            3 => _ = n.shards[1].commit(),
            4 => n.send(1),
            _ => _ = n.arrive(1, 0, 1),
        }
        n.shards.iter_mut().for_each(|s| _ = s.run_follow_ups());
        let open = n.shards[0].objects().any(|(id, o)| *id == a && o.payload.len() > PAYLOAD_LEN);
        let p = n.shards[0].delete(a, APPLIED);
        let deleted = n.shards[0].ready(p).unwrap().status == Status::Ok;
        assert!(!(open && deleted));
    };
    let mut ends = [0; 3];
    for exists in [true, false] {
        for first in 0..12 {
            for second in 0..12 {
                let d = TestDir::new("transfer-delete");
                let mut n = Node::start(&d, 2);
                let (a, b) = (n.create(5, 0), n.create(0, 1));
                let nobody = (0..).map(|i| ObjectId::new(3, i)).find(|&id| owner(id, 2) == 1).unwrap();
                assert_eq!(n.transfer(a, if exists { b } else { nobody }, 5), Status::Ok);
                for steps in [first, second] {
                    (0..steps).for_each(|k| step(&mut n, a, k));
                    n.crash(2);
                }
                n.settle();
                assert_eq!(n.open(), 0);
                let left = (n.balance(a), n.balance(b));
                let end = [(Some(5), Some(0)), (Some(0), Some(5)), (None, Some(5))].iter().position(|&e| e == left);
                ends[end.unwrap_or_else(|| panic!("{exists} {first} {second}: {left:?}"))] += 1;
                assert!(exists || end == Some(0));
            }
        }
    }
    assert!(ends.iter().all(|&n| n > 0), "{ends:?}");
}

/// Two accounts of one shard, and a session as the source's: the last write is cut off at every 56th byte. The transfer
/// shows on both or on neither.
#[test]
fn a_group_cut_off_anywhere_changes_both_accounts_or_none() {
    let d = TestDir::new("transfer-cut");
    let mut n = Node::start(&d, 1);
    let p = n.shards[0].open_session();
    let session = n.shards[0].wait(p).id;
    let (a, b) = (n.create(9, 0), n.create(0, 0));
    let seg = wal::segments(d.path(), 0).unwrap().pop().unwrap();
    let seg = wal::stream_dir(d.path(), 0).join(format!("{seg:016x}.wal"));
    let end = |file: &[u8]| file.iter().rposition(|&b| b != 0).unwrap() / BLOCK * BLOCK + BLOCK;
    let before = end(&std::fs::read(&seg).unwrap());
    let transfer = |s: &mut Shard| {
        let opts = ExecOptions { session: Some(Seq { session, n: 1 }), ..Default::default() };
        let p = s.execute(a, OP_TRANSFER, &transfer_args(b, 5, 1), opts);
        s.wait(p)
    };
    assert_eq!(transfer(&mut n.shards[0]).status, Status::Ok);
    drop(n);
    let whole = std::fs::read(&seg).unwrap();
    let mut kept = [0; 2];
    for cut in (before..=end(&whole)).step_by(56) {
        let c = TestDir::new("transfer-cut-copy");
        assert!(Command::new("cp").arg("-a").arg(d.path()).arg(c.path()).status().unwrap().success());
        let to = wal::stream_dir(c.path(), 0).join(seg.file_name().unwrap());
        let f = std::fs::File::options().write(true).open(&to).unwrap();
        f.write_all_at(&vec![0; end(&whole) - cut], cut as u64).unwrap();
        let mut n = Node::start(&c, 1);
        let is = (n.balance(a), n.balance(b));
        assert!(matches!(is, (Some(9), Some(0)) | (Some(4), Some(5))), "cut at {cut}: {is:?}");
        let r = transfer(&mut n.shards[0]);
        assert_eq!((r.status, r.replayed), (Status::Ok, is.1 == Some(5)), "cut at {cut}");
        assert_eq!((n.balance(a), n.balance(b)), (Some(4), Some(5)), "cut at {cut}");
        kept[usize::from(r.replayed)] += 1;
    }
    assert!(kept[0] > 0 && kept[1] > 0, "{kept:?}");
}

/// A refusal for the second account's sake tells of its last change, so it waits for that.
#[test]
fn a_refusal_waits_for_the_account_it_was_decided_on() {
    let d = TestDir::new("transfer-refusal");
    let mut n = Node::start(&d, 1);
    let (a, b) = (n.create(9, 0), n.create(i64::MAX - 1, 0));
    let ask = |n: &mut Node, amount| {
        n.shards[0].execute(a, OP_TRANSFER, &transfer_args(b, amount, 1), ExecOptions::default())
    };
    let p = ask(&mut n, 2);
    let r = n.shards[0].ready(p).unwrap();
    assert_eq!((r.status, r.app_code), (Status::App, APP_OVERFLOW));
    n.exec(b, OP_DEPOSIT, &amount_args(1, 1));
    let (short, full) = (ask(&mut n, 10), ask(&mut n, 1));
    assert_eq!(n.shards[0].ready(short).unwrap().app_code, APP_INSUFFICIENT_FUNDS);
    let full = n.shards[0].ready(full).unwrap_err();
    n.shards[0].commit();
    assert_eq!(n.shards[0].ready(full).unwrap().app_code, APP_OVERFLOW);
}

/// Something that is no account is as good as nobody, on either shard, and so is one just deleted.
#[test]
fn only_an_account_can_be_paid() {
    let d = TestDir::new("transfer-type");
    let mut n = Node::start(&d, 2);
    let a = n.create(9, 0);
    let sessions = [0, 1].map(|s| {
        let p = n.shards[s].open_session();
        n.shards[s].wait(p).id
    });
    let gone = [0, 1].map(|s| {
        let id = n.create(0, s);
        let p = n.shards[s].delete(id, APPLIED);
        assert_eq!(n.shards[s].ready(p).unwrap().status, Status::Ok);
        id
    });
    for to in sessions.into_iter().chain(gone) {
        assert_eq!(n.transfer(a, to, 5), Status::Ok);
        assert_eq!(n.open(), 1);
        n.settle();
        assert_eq!(n.balance(a), Some(9), "to {to}");
    }
}

/// More accounts than one turn takes up again after a start, and more than the budget has room for.
#[test]
fn every_open_transfer_is_taken_up_after_a_start() {
    for (budget, first) in [(1024, 256), (10, 10)] {
        let d = TestDir::new("transfer-pages");
        let mut n = Node::start(&d, 2);
        let to = n.create(0, 1);
        let from: Vec<_> = (0..600).map(|_| n.create(1, 0)).collect();
        for &a in &from {
            assert_eq!(n.transfer(a, to, 1), Status::Ok);
        }
        n.shards[0].commit();
        n.intake.budget = budget;
        n.crash(2);
        assert!(n.shards[0].run_follow_ups());
        let g = n.shards[0].intake_gauges();
        assert_eq!((g.intake_exchanges_live, g.intake_resume_active), (first, 1));
        n.settle();
        n.check_quiet();
        assert!(n.shards[0].intake_gauges().intake_exchanges_live_peak <= budget);
        assert_eq!(n.balance(to), Some(600));
    }
}

/// The one that replaced it does.
#[test]
fn a_fenced_primary_runs_no_follow_up() {
    let d = TestDir::new("fenced");
    let mut n = Node::start(&d, 2);
    let (a, b) = (n.create(100, 0), n.create(0, 1));
    assert_eq!(n.transfer(a, b, 7), Status::Ok);
    for s in &mut n.shards {
        s.commit();
    }
    n.send(0);
    assert_eq!(n.arrive(0, 1, 1), 1); // the payment is there, and has not run
    let ends = |n: &Node| n.shards.iter().map(|s| s.wal().unwrap().next_lsn()).collect::<Vec<_>>();
    let before = ends(&n);
    n.shards[0].progress().fenced.store(true, Ordering::Release);
    assert!(!n.shards.iter_mut().any(|s| s.run_follow_ups()));
    assert_eq!((ends(&n), n.shards[1].intake_gauges().intake_staged_now), (before, 1));
    n.crash(2);
    n.settle();
    assert_eq!([a, b].map(|id| n.balance(id)), [Some(93), Some(7)]);
}

/// F1: the disk of shard 3 stands still while everybody pays its accounts, and it pays theirs. Its log takes no more
/// than its limit, the rest wait within theirs, and nothing is lost.
#[test]
fn a_shard_whose_disk_stands_still_is_not_flooded() {
    let d = TestDir::new("transfer-flood");
    let admission = Admission { wal_buffer_bytes: 128 << 10, ..Admission::default() };
    let mut n = Node::start_as(&d, 4, Intake::default(), admission);
    let ids: Vec<Vec<_>> = (0..4).map(|s| (0..40).map(|_| n.create(1000, s)).collect()).collect();
    let (mut sent, mut refused) = ([0; 4], [0; 4]);
    for round in 0..60 {
        for s in 0..4 {
            for i in 0..40 {
                let to = if s == 3 { ids[round % 3][i] } else { ids[3][i] };
                match n.transfer(ids[s][i], to, 1) {
                    Status::Ok => sent[s] += 1,
                    Status::Overloaded => refused[s] += 1,
                    other => panic!("{other:?}"),
                }
            }
            if s != 3 {
                n.shards[s].commit();
            }
            n.send(s);
            for to in (0..4).filter(|&to| to != s) {
                n.deliver(s, to);
            }
            n.check_limits();
        }
    }
    let g = n.shards[3].intake_gauges();
    assert!(g.intake_gate_open == 0 && g.intake_gated != 0 && g.intake_staged_now == 3 * 64, "{g:?}");
    assert!(sent[..3] == [1024; 3] && sent[3] > 20 && refused.iter().all(|&r| r > 0), "{sent:?} {refused:?}");
    n.settle();
    n.check_quiet();
    let paid: i64 = ids[3].iter().map(|&id| n.balance(id).unwrap() - 1000).sum();
    assert_eq!(paid, 3 * 1024 - sent[3]);
}

/// With the limits switched off an owner takes what other shards forward, however much waits on it.
#[test]
fn an_owner_refuses_forwarded_changes_only_with_limits_on() {
    for on in [true, false] {
        let d = TestDir::new("transfer-owner");
        let intake = Intake { on, budget: 2000, ..Intake::default() };
        let mut n = Node::start_as(&d, 2, intake, Admission::default());
        let (from, to): (Vec<_>, _) = ((0..60).map(|_| n.create(1000, 0)).collect(), n.create(0, 1));
        for i in 0..1200 {
            assert_eq!(n.transfer(from[i % 60], to, 1), Status::Ok);
            assert_eq!(n.shards[0].refuses_forwarded(None), on && i >= 1024, "{i}");
        }
    }
}

/// F3: no log is synced while each of eight shards pays all others, with a window of 1, a budget of 4 and the least
/// room a log can have. Once they are synced again nobody waits for anybody for good.
#[test]
fn shards_that_all_stand_still_do_not_lock_each_other() {
    let d = TestDir::new("transfer-lock");
    let intake = Intake { window: 1, budget: 4, ..Intake::default() };
    let mut n = Node::start_as(&d, 8, intake, Admission { wal_buffer_bytes: 1, ..Admission::default() });
    let ids: Vec<_> = (0..8).map(|s| n.create(1000, s)).collect();
    let (mut now, mut started) = ([1000; 8], 0);
    for synced in [false, true, false] {
        for round in 0..30 {
            for s in 0..8 {
                let to = (s + 1 + round % 7) % 8;
                if n.transfer(ids[s], ids[to], 1) == Status::Ok {
                    (now[s], now[to]) = (now[s] - 1, now[to] + 1);
                    started += 1;
                }
                if synced {
                    n.shards[s].commit();
                }
                n.deliver(s, to);
                n.check_limits();
            }
        }
        assert!(n.shards.iter().all(|s| s.intake_gauges().intake_exchanges_live <= 4));
    }
    assert!(started > 2 * 8 * 4, "{started}");
    n.settle();
    n.check_quiet();
    assert_eq!(ids.iter().map(|&id| n.balance(id).unwrap()).collect::<Vec<_>>(), now);
}
