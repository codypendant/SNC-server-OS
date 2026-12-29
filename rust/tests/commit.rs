//! Commit on the sync thread: the shard keeps working, and nothing is answered as durable before its flush ended.
//! `notify` runs on that thread, so a notify that blocks holds the next flush.

use std::cell::Cell;
use std::path::Path;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::{sleep, spawn};
use std::time::{Duration, Instant};

use snc_core::account::{OP_DEPOSIT, OP_GET_BALANCE, TYPE_ID, amount_args, create_args};
use snc_core::testdir::{TestDir, leases};
use snc_core::{Config, ExecOptions, ObjectId, OpenError, Pending, Reply, Shard, Status, recover};

const NOW: Duration = Duration::ZERO;
const NEVER: Duration = Duration::from_secs(3600);

struct Held {
    /// One message lets the sync thread go on after a flush. Before `shard`, whose drop waits for that thread.
    go: Sender<()>,
    shard: Shard,
    /// One message per flush that ended.
    ended: Receiver<()>,
}

fn start(dir: &Path, notify: impl Fn() + Send + 'static) -> Shard {
    let notify = Cell::new(Some(Box::new(notify) as Box<dyn Fn() + Send>));
    let (_, mut one) = Shard::start(dir, &leases(), &Config::default(), 1, |_| {}, |_| notify.take().unwrap()).unwrap();
    one.pop().unwrap()
}

impl Held {
    fn start(dir: &Path) -> Held {
        let (tell, ended) = channel();
        let (go, wait) = channel::<()>();
        let notify = move || {
            let _ = tell.send(());
            let _ = wait.recv();
        };
        Held { shard: start(dir, notify), ended, go }
    }

    fn create(&mut self) -> Pending {
        self.shard.create(TYPE_ID, &create_args(100, 1, b"a@b", b"n"))
    }

    fn deposit(&mut self, id: ObjectId) -> Pending {
        self.shard.execute(id, OP_DEPOSIT, &amount_args(1, 0), ExecOptions::default())
    }

    fn read(&mut self, id: ObjectId, allow_undurable: bool) -> Pending {
        self.shard.execute(id, OP_GET_BALANCE, &[], ExecOptions { allow_undurable, ..ExecOptions::default() })
    }

    /// Waits for the flush in flight and takes it in.
    fn end(&mut self) {
        self.ended.recv_timeout(Duration::from_secs(10)).unwrap();
        self.shard.poll_commit(NEVER);
    }

    fn ready(&mut self, p: Pending) -> Reply {
        self.shard.ready(p).unwrap()
    }
}

#[test]
fn the_shard_works_on_while_a_flush_is_in_flight() {
    let dir = TestDir::new("inflight");
    let mut h = Held::start(dir.path());
    let a = h.create();
    h.shard.poll_commit(NOW);
    h.end();
    let a = h.ready(a).id;

    let b = h.create();
    h.shard.poll_commit(NOW); // held behind the first
    let read = h.read(a, false);
    assert_eq!(h.ready(read).status, Status::Ok);
    let write = h.deposit(a);
    let after = h.read(a, false);
    let undurable = h.read(a, true);
    assert_eq!(h.ready(undurable).version, 2);
    h.shard.poll_commit(NOW); // one flush at a time
    assert!(!h.shard.gathering());
    let b = h.shard.ready(b).unwrap_err();

    h.go.send(()).unwrap();
    h.end();
    assert_eq!(h.ready(b).status, Status::Ok);
    let write = h.shard.ready(write).unwrap_err();
    let after = h.shard.ready(after).unwrap_err();
    assert!(h.shard.gathering());
    h.shard.poll_commit(NOW);
    h.go.send(()).unwrap();
    h.end();
    assert_eq!((h.ready(write).version, h.ready(after).version), (2, 2));
}

/// Not with `cp`: until its exec a child holds copies of our descriptors, so another test's lock looks taken (InUse).
fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().map(Result::unwrap) {
        let to = to.join(e.file_name());
        if e.file_type().unwrap().is_dir() {
            copy_dir(&e.path(), &to);
        } else {
            std::fs::copy(e.path(), to).unwrap();
        }
    }
}

#[test]
fn what_is_answered_as_durable_is_on_disk() {
    let dir = TestDir::new("ondisk");
    let mut h = Held::start(&dir.path().join("d"));
    for _ in 0..100 {
        h.go.send(()).unwrap();
    }
    let mut waiting = Vec::new();
    for round in 0..20u64 {
        for _ in 0..round * 10 {
            waiting.push(h.create());
        }
        h.shard.poll_commit(NOW);
        let copy = TestDir::new("copy");
        let ready: Vec<Reply>;
        (ready, waiting) = {
            let (mut r, mut w) = (Vec::new(), Vec::new());
            for p in waiting {
                match h.shard.ready(p) {
                    Ok(reply) => r.push(reply),
                    Err(p) => w.push(p),
                }
            }
            (r, w)
        };
        copy_dir(&dir.path().join("d"), copy.path());
        let (objects, ..) = recover(copy.path()).unwrap();
        for r in ready {
            assert!(r.durable && objects.contains_key(&r.id));
        }
    }
}

#[test]
fn a_flush_waits_for_the_group_time_or_64_kib() {
    let dir = TestDir::new("group");
    let mut h = Held::start(dir.path());
    let group = Duration::from_millis(100);
    sleep(group);
    let t = Instant::now();
    let p = h.create();
    h.shard.poll_commit(group);
    assert!(h.shard.gathering() || t.elapsed() >= group);
    while h.shard.gathering() {
        h.shard.poll_commit(group);
    }
    assert!(t.elapsed() >= group);
    h.end();
    h.ready(p);
    h.go.send(()).unwrap();

    let mut bytes = 0;
    while bytes < 64 << 10 {
        h.shard.poll_commit(NEVER);
        assert!(bytes == 0 || h.shard.gathering(), "flushed at {bytes}");
        let _ = h.create();
        bytes += 256; // a create record
    }
    h.shard.poll_commit(NEVER);
    assert!(!h.shard.gathering());
}

#[test]
fn a_full_buffer_waits_for_the_flush_in_flight() {
    let dir = TestDir::new("full");
    let mut h = Held::start(dir.path());
    let first = h.create();
    h.shard.poll_commit(NOW);
    let id = h.shard.wait(first).id;
    let _ = h.create();
    h.shard.poll_commit(NOW); // held
    let go = h.go.clone();
    let t = spawn(move || {
        sleep(Duration::from_millis(100));
        for _ in 0..100 {
            go.send(()).unwrap();
        }
    });
    let ps: Vec<Pending> = (0..30_000).map(|_| h.deposit(id)).collect();
    t.join().unwrap();
    for (i, p) in ps.into_iter().enumerate() {
        assert_eq!(h.shard.wait(p).version, i as u64 + 2);
    }
    drop(h);
    let (objects, ..) = recover(dir.path()).unwrap();
    assert_eq!(objects[&id].version, 30_001);
}

#[test]
fn the_directory_stays_locked_until_the_last_flush_ended() {
    let dir = TestDir::new("droplock");
    let mut h = Held::start(dir.path());
    let first = h.create();
    h.shard.poll_commit(NOW);
    h.end();
    let first = h.ready(first).id;
    let _ = h.create();
    h.shard.poll_commit(NOW); // held
    let Held { shard, ended, go } = h;
    let t = spawn(move || drop(shard));
    sleep(Duration::from_millis(100));
    assert!(matches!(Shard::open(dir.path(), &leases()), Err(OpenError::InUse)));
    drop(go);
    t.join().unwrap();
    drop(ended);
    let shard = Shard::open(dir.path(), &leases()).unwrap();
    assert_eq!(shard.objects().count(), 2);
    assert!(shard.objects().any(|(id, _)| *id == first));
}

#[test]
fn a_delete_shows_only_once_it_is_durable() {
    let dir = TestDir::new("delete");
    let mut h = Held::start(dir.path());
    let p = h.shard.create(TYPE_ID, &create_args(0, 1, b"a@b", b"n"));
    h.shard.poll_commit(NOW);
    h.end();
    let id = h.ready(p).id;
    let p = h.shard.delete(id, ExecOptions::default());
    h.shard.poll_commit(NOW); // held
    let gone = h.read(id, false);
    let gone = h.shard.ready(gone).unwrap_err();
    h.go.send(()).unwrap();
    h.end();
    assert_eq!((h.ready(p).status, h.ready(gone).status), (Status::Ok, Status::NotFound));
    // Nothing is left of it that could be durable.
    let gone = h.read(id, true);
    assert!(!h.ready(gone).durable);
}
