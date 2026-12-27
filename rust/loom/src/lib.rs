//! Runs the ring of `rust/src/ring` under loom, which tries every interleaving, stale reads included, but not the
//! reordering of a load after a later store (load buffering). Run it in this folder: `cargo test --release`.
#![cfg(test)]

#[cfg(not(loom))]
compile_error!("run cargo in rust/loom, whose .cargo/config.toml sets --cfg loom");

#[allow(dead_code)]
#[path = "../../src/ring/mod.rs"]
mod ring;

use loom::sync::{Arc, Notify};
use loom::thread;
use ring::{Port, mesh};

fn pair<T: Send>(slots: usize, overflow: usize) -> (Port<T>, Port<T>) {
    let mut p = mesh(2, slots, overflow);
    let b = p.pop().unwrap();
    (p.pop().unwrap(), b)
}

/// Receives `n` numbered messages, sleeping without a timeout. A lost wake-up is a deadlock, which loom reports.
fn receive(b: &mut Port<u32>, wake: &Notify, n: u32) {
    let mut next = 0;
    while next < n {
        let did = b.inbox.drain(1, |m| {
            assert_eq!(m, next);
            next += 1;
        });
        if !did && b.inbox.going_to_sleep() {
            wake.wait();
            b.inbox.woke();
        }
    }
}

/// Three messages through two slots, so the ring fills, a slot is reused and the third goes through the overflow.
#[test]
fn full_ring_keeps_order_and_wakes() {
    loom::model(|| {
        let (mut a, mut b) = pair(2, 1);
        let wake = Arc::new(Notify::new());
        let w = wake.clone();
        let t = thread::spawn(move || {
            for i in 0..3 {
                a.outbox.send(1, i).unwrap();
            }
            while a.outbox.flush(|_| w.notify()) {
                thread::yield_now();
            }
        });
        receive(&mut b, &wake, 3);
        t.join().unwrap();
    });
}

/// `publish` shows a message before `flush` does the wake-up check.
#[test]
fn early_publish_still_wakes() {
    loom::model(|| {
        let (mut a, mut b) = pair(2, 0);
        let wake = Arc::new(Notify::new());
        let w = wake.clone();
        let t = thread::spawn(move || {
            a.outbox.send(1, 0).unwrap();
            a.outbox.publish(1);
            a.outbox.flush(|_| w.notify());
        });
        receive(&mut b, &wake, 1);
        t.join().unwrap();
    });
}

/// Two shards wake one receiver. Limited to three preemptions: all interleavings take too long.
#[test]
fn two_senders_one_sleeper() {
    let mut limited = loom::model::Builder::new();
    limited.preemption_bound = Some(3);
    limited.check(|| {
        let mut p = mesh::<u32>(3, 2, 0);
        let mut c = p.pop().unwrap();
        let wake = Arc::new(Notify::new());
        for mut a in p {
            let w = wake.clone();
            thread::spawn(move || {
                a.outbox.send(2, 1).unwrap();
                a.outbox.flush(|_| w.notify());
            });
        }
        let mut n = 0;
        while n < 2 {
            if !c.inbox.drain(4, |m| n += m) && c.inbox.going_to_sleep() {
                wake.wait();
                c.inbox.woke();
            }
        }
    });
}

/// Either side may go first with messages unread. Loom fails the run if a value leaks or is dropped twice.
#[test]
fn dropped_with_messages_inside() {
    loom::model(|| {
        let (mut a, mut b) = pair(2, 1);
        let t = thread::spawn(move || {
            for i in 0..3 {
                a.outbox.send(1, Arc::new(i)).unwrap();
            }
            a.outbox.flush(|_| ());
        });
        b.inbox.drain(1, |m| assert_eq!(*m, 0));
        drop(b);
        t.join().unwrap();
    });
}
