//! The rings between shards (`src/ring`). The refusal and order cases follow tests/test_request_order.cpp.

use snc_core::ring::{BATCH_MAX, Outbox, Port, Requests, RingStats, mesh};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Barrier};
use std::thread;
use std::time::Duration;

#[derive(Debug, PartialEq)]
enum Msg {
    One(u32),
    Many(Vec<u32>),
    Direct(u32),
}
impl From<u32> for Msg {
    fn from(r: u32) -> Self {
        Msg::One(r)
    }
}
impl From<Vec<u32>> for Msg {
    fn from(r: Vec<u32>) -> Self {
        Msg::Many(r)
    }
}
use Msg::*;

fn drained<T>(p: &mut Port<T>, max: usize) -> Vec<T> {
    let mut got = Vec::new();
    p.inbox.drain(max, |m| got.push(m));
    got
}

fn numbers(msgs: Vec<Msg>) -> Vec<u32> {
    msgs.into_iter()
        .flat_map(|m| match m {
            One(n) | Direct(n) => vec![n],
            Many(v) => v,
        })
        .collect()
}

/// Shard 0's requests, and the ports of the other shards.
fn requests(shards: usize, slots: usize, overflow: usize) -> (Requests<u32, Msg>, Vec<Port<Msg>>) {
    let mut ports = mesh(shards, slots, overflow);
    let me = ports.remove(0);
    (Requests::new(me.outbox), ports)
}

fn panics(f: impl FnOnce()) -> bool {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).is_err()
}

fn fill(out: &mut Outbox<Msg>, dst: usize) {
    while out.send(dst, Direct(u32::MAX)).is_ok() {}
}

#[test]
fn full_ring_then_overflow_then_refusal() {
    let mut p = mesh::<u32>(2, 4, 3);
    let mut b = p.pop().unwrap();
    let mut a = p.pop().unwrap();
    for i in 0..7 {
        assert_eq!(a.outbox.send(1, i), Ok(()));
    }
    assert_eq!(a.outbox.send(1, 7), Err(7));
    a.outbox.deliver(1, 8);
    assert_eq!(a.outbox.overflow_queued(), 4);
    assert_eq!(drained(&mut b, 32), []); // nothing is visible before a publish

    assert!(a.outbox.flush(|_| panic!("nobody sleeps")));
    assert_eq!(drained(&mut b, 3), [0, 1, 2]);
    // The ring has room, but queued messages go first.
    assert_eq!(a.outbox.send(1, 9), Err(9));
    assert!(a.outbox.flush(|_| ()));
    assert_eq!(a.outbox.send(1, 10), Ok(()));
    assert_eq!(drained(&mut b, 32), [3, 4, 5, 6]);
    assert!(!a.outbox.flush(|_| ()));
    assert_eq!(drained(&mut b, 32), [8, 10]);
    assert_eq!(a.outbox.stats(1), RingStats { msgs: 9, full: 7, refused: 2 });
    assert_eq!(a.outbox.stats(0), RingStats::default());
}

#[test]
fn a_handler_sends_while_it_drains() {
    let mut p = mesh::<u32>(3, 4, 0);
    for (src, port) in p.iter_mut().take(2).enumerate() {
        port.outbox.send(2, src as u32).unwrap();
        port.outbox.flush(|_| ());
    }
    let Port { inbox, outbox } = &mut p[2];
    assert!(inbox.drain(32, |m| outbox.send(m as usize, m + 10).unwrap()));
    assert!(!inbox.drain(32, |_| ()));
    outbox.flush(|_| ());
    assert_eq!(drained(&mut p[0], 32), [10]);
    assert_eq!(drained(&mut p[1], 32), [11]);
}

#[test]
fn wakes_only_a_sleeping_receiver_and_only_at_the_flush() {
    let mut p = mesh::<u32>(2, 4, 0);
    let mut b = p.pop().unwrap();
    let mut a = p.pop().unwrap();
    let mut wakes = Vec::new();
    a.outbox.send(1, 1).unwrap();
    assert!(b.inbox.going_to_sleep(), "not published yet");
    a.outbox.publish(1);
    a.outbox.flush(|s| wakes.push(s));
    assert_eq!(wakes, [1]);
    a.outbox.flush(|_| panic!("nothing new"));
    b.inbox.woke();
    assert!(!b.inbox.going_to_sleep(), "a message waits");
    a.outbox.send(1, 2).unwrap();
    a.outbox.flush(|_| panic!("awake"));
    assert_eq!(drained(&mut b, 32), [1, 2]);
}

#[test]
fn every_message_is_dropped_once() {
    let token = Arc::new(());
    for (slots, read) in [(4, 0), (4, 2), (16, 9)] {
        let mut p = mesh::<Arc<()>>(2, slots, 100);
        for _ in 0..10 {
            p[0].outbox.deliver(1, token.clone());
        }
        p[0].outbox.flush(|_| ());
        p[0].outbox.deliver(1, token.clone()); // never published
        drop(drained(&mut p[1], read));
        let b = p.pop();
        drop(p);
        drop(b);
        assert_eq!(Arc::strong_count(&token), 1);
    }
}

#[test]
fn a_panicking_handler_loses_only_its_message() {
    for bad in 0..4 {
        for goes_on in [true, false] {
            let token = Arc::new(());
            let mut p = mesh::<(u32, Arc<()>)>(2, 4, 2);
            for i in 0..6 {
                p[0].outbox.send(1, (i, token.clone())).unwrap();
            }
            p[0].outbox.flush(|_| ());
            let inbox = &mut p[1].inbox;
            assert!(panics(|| {
                inbox.drain(32, |m| assert_ne!(m.0, bad));
            }));
            if goes_on {
                let mut rest = drained(&mut p[1], 32);
                p[0].outbox.flush(|_| ());
                rest.extend(drained(&mut p[1], 32));
                assert_eq!(rest.iter().map(|m| m.0).collect::<Vec<_>>(), (bad + 1..6).collect::<Vec<_>>());
            }
            drop(p);
            assert_eq!(Arc::strong_count(&token), 1);
        }
    }
}

#[test]
#[should_panic(expected = "no ring to itself")]
fn sending_to_the_own_shard_panics() {
    let _ = mesh::<u32>(2, 4, 0)[0].outbox.send(0, 1);
}

#[test]
#[should_panic(expected = "no ring to itself")]
fn batching_to_the_own_shard_panics() {
    requests(2, 4, 0).0.batch(0, 1);
}

#[test]
#[should_panic(expected = "power of two")]
fn slots_must_be_a_power_of_two() {
    mesh::<u32>(2, 6, 0);
}

/// Every shard streams numbered messages to every other through tiny rings and sleeps without a timeout when idle, so
/// a lost wake-up hangs and a lost or reordered message fails.
#[test]
fn stress_order_and_wakeups() {
    const SHARDS: usize = 4;
    const EACH: u64 = if cfg!(miri) { 60 } else { 100_000 };
    let ports = mesh::<(usize, u64)>(SHARDS, 8, 32);
    let start = Arc::new(Barrier::new(SHARDS + 1));
    let (tx, rx) = std::sync::mpsc::channel::<Vec<thread::Thread>>();
    let rx = Arc::new(std::sync::Mutex::new(rx));
    let sleeps = Arc::new(AtomicU64::new(0));
    let workers: Vec<_> = ports
        .into_iter()
        .enumerate()
        .map(|(me, Port { mut inbox, mut outbox })| {
            let (start, rx, sleeps) = (start.clone(), rx.clone(), sleeps.clone());
            thread::spawn(move || {
                start.wait();
                let all = rx.lock().unwrap().recv().unwrap();
                let (mut next, mut seen) = ([0u64; SHARDS], [0u64; SHARDS]);
                loop {
                    let mut did = inbox.drain(32, |(src, n)| {
                        assert_eq!(n, seen[src]);
                        seen[src] += 1;
                    });
                    for dst in (0..SHARDS).filter(|&d| d != me) {
                        // Shard 3 sends one at a time, so the others run dry and sleep.
                        for _ in 0..if me == 3 { 1 } else { 16 } {
                            if next[dst] == EACH || outbox.send(dst, (me, next[dst])).is_err() {
                                break;
                            }
                            next[dst] += 1;
                            did = true;
                        }
                    }
                    let queued = outbox.flush(|dst| all[dst].unpark());
                    if did || queued {
                        continue;
                    }
                    if (0..SHARDS).all(|s| s == me || (seen[s] == EACH && next[s] == EACH)) {
                        return;
                    }
                    if inbox.going_to_sleep() {
                        sleeps.fetch_add(1, Ordering::Relaxed);
                        thread::park();
                        inbox.woke();
                    }
                }
            })
        })
        .collect();
    let threads: Vec<_> = workers.iter().map(|w| w.thread().clone()).collect();
    for _ in 0..SHARDS {
        tx.send(threads.clone()).unwrap();
    }
    start.wait();
    let (done_tx, done_rx) = std::sync::mpsc::channel();
    thread::spawn(move || {
        let ok = workers.into_iter().all(|w| w.join().is_ok());
        done_tx.send(ok).unwrap();
    });
    assert!(done_rx.recv_timeout(Duration::from_secs(300)).expect("a shard never woke"));
    println!("{} sleeps", sleeps.load(Ordering::Relaxed));
}

#[test]
fn batches_travel_together() {
    let (mut q, mut p) = requests(2, 8, 0);
    q.batch(1, 7);
    assert!(q.end_turn().is_empty());
    for i in 0..BATCH_MAX as u32 + 2 {
        q.batch(1, i);
    }
    assert!(q.end_turn().is_empty());
    q.outbox.flush(|_| ());
    let full: Vec<u32> = (0..BATCH_MAX as u32).collect();
    assert_eq!(drained(&mut p[0], 32), [One(7), Many(full), Many(vec![32, 33])]);
}

/// A panic while one shard's batch is sent leaves the others' batches to the next turn.
#[test]
fn a_panic_at_the_end_of_the_turn_strands_no_batch() {
    struct Picky(u32);
    impl From<u32> for Picky {
        fn from(r: u32) -> Self {
            assert_ne!(r, 0);
            Picky(r)
        }
    }
    impl From<Vec<u32>> for Picky {
        fn from(_: Vec<u32>) -> Self {
            unreachable!()
        }
    }
    let mut p = mesh::<Picky>(3, 4, 0);
    let mut c = p.pop().unwrap();
    let mut q = Requests::new(p.remove(0).outbox);
    q.batch(1, 0);
    q.batch(2, 7);
    assert!(panics(|| drop(q.end_turn())));
    assert!(q.end_turn().is_empty());
    q.outbox.flush(|_| ());
    assert_eq!(drained(&mut c, 32).iter().map(|m| m.0).collect::<Vec<_>>(), [7]);
}

#[test]
fn a_panicking_wake_is_repeated() {
    let mut p = mesh::<u32>(3, 4, 0);
    let mut a = p.remove(0);
    for (dst, b) in (1..).zip(&p) {
        assert!(b.inbox.going_to_sleep());
        a.outbox.send(dst, 1).unwrap();
    }
    assert!(panics(|| {
        a.outbox.flush(|_| panic!());
    }));
    let mut woken = Vec::new();
    a.outbox.flush(|s| woken.push(s));
    assert_eq!(woken, [1, 2]);
}

/// AFR-R-04: a direct request, or a lookup's query, does not overtake the waiting batch.
#[test]
fn requests_arrive_in_the_order_of_issue() {
    let (mut q, mut p) = requests(3, 256, 0);
    let mut x = 1u32;
    let (mut issued, mut got) = ([const { Vec::new() }; 2], [const { Vec::new() }; 2]);
    for n in 0..if cfg!(miri) { 500 } else { 20_000 } {
        x = x.wrapping_mul(48_271) % 0x7fff_ffff;
        let to = (x >> 8) as usize % 2;
        issued[to].push(n);
        match (x >> 4) % 4 {
            0 => q.direct(to + 1, Direct(n)).unwrap(),
            _ => q.batch(to + 1, n),
        }
        if (x >> 12).is_multiple_of(50) {
            assert!(q.end_turn().is_empty());
            q.outbox.flush(|_| ());
            for (g, p) in got.iter_mut().zip(&mut p) {
                g.extend(numbers(drained(p, 256)));
            }
        }
    }
    assert!(q.end_turn().is_empty());
    q.outbox.flush(|_| ());
    for (g, p) in got.iter_mut().zip(&mut p) {
        g.extend(numbers(drained(p, 256)));
    }
    assert_eq!(got, issued);
}

/// AFR-R-57: every refused request is answered once and never runs, whatever its completion issues.
#[test]
fn refused_batch_whose_completions_issue_more() {
    for again in 0..3 {
        let (mut q, mut p) = requests(2, 4, 2);
        fill(&mut q.outbox, 1);
        for i in 0..4 {
            q.batch(1, i);
        }
        let refused = q.end_turn();
        assert_eq!(refused, [0, 1, 2, 3]);
        let mut next = 4;
        for _ in refused {
            for _ in 0..again {
                q.batch(1, next);
                next += 1;
            }
        }
        q.outbox.flush(|_| ());
        drained(&mut p[0], 32);
        q.outbox.flush(|_| ());
        drained(&mut p[0], 32);
        assert!(q.end_turn().is_empty());
        q.outbox.flush(|_| ());
        assert_eq!(numbers(drained(&mut p[0], 32)), (4..next).collect::<Vec<_>>());
    }
}

/// AFR-R-57: a full shard's refusals, retried forever, hold back no other shard's batch and come once per turn.
#[test]
fn a_full_shard_does_not_block_another() {
    let (mut q, mut p) = requests(3, 4, 2);
    fill(&mut q.outbox, 2);
    q.batch(2, 1);
    q.batch(1, 2);
    for _ in 0..100 {
        let refused = q.end_turn();
        assert_eq!(refused, [1]);
        for r in refused {
            q.batch(2, r);
        }
        q.outbox.flush(|_| ());
    }
    assert_eq!(drained(&mut p[0], 32), [One(2)]);
}

/// A batch filled and refused in the middle of a turn: its refusals wait for the end of the turn, after the lookup's
/// queries, also when the ring has drained by then.
#[test]
fn a_refusal_waits_for_the_end_of_the_turn() {
    let (mut q, mut p) = requests(2, 4, 0);
    fill(&mut q.outbox, 1);
    q.outbox.flush(|_| ());
    for i in 0..BATCH_MAX as u32 {
        q.batch(1, i);
    }
    assert_eq!(q.direct(1, Direct(50)), Err(Direct(50)));
    drained(&mut p[0], 32);
    q.batch(1, 100);
    q.direct(1, Direct(101)).unwrap();
    assert_eq!(q.end_turn(), (0..BATCH_MAX as u32).collect::<Vec<_>>());
    q.outbox.flush(|_| ());
    assert_eq!(drained(&mut p[0], 32), [One(100), Direct(101)]);
}

/// The same random calls to the C++ ring code (tests/ring_script.cpp) and to this one, one thread, every answer
/// compared.
#[test]
#[ignore = "needs SNC_CXX_RING, the ring_script binary"]
fn differential_against_cxx() {
    use std::fmt::Write as _;
    use std::io::Write as _;
    use std::process::{Command, Stdio};
    let bin = std::env::var("SNC_CXX_RING").expect("SNC_CXX_RING");
    let mut seen = [0u64; 5]; // refusals, wake-ups, sleeps refused, still queued, messages
    for (seed, (slots, overflow, batch)) in [(2, 0, 1), (2, 3, 32), (4, 5, 3), (8, 0, 64), (8, 16, 5), (256, 256, 32)]
        .into_iter()
        .cycle()
        .take(60)
        .enumerate()
    {
        let mut x = seed as u64 + 1;
        let mut rng = |n: u64| {
            x = x.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (x >> 33) % n
        };
        let (mut script, mut want) = (format!("{slots} {overflow} {batch}\n"), String::new());
        let mut ports = mesh::<u64>(2, slots, overflow);
        let mut b = ports.pop().unwrap();
        let mut a = ports.pop().unwrap();
        let mut ids = 0..;
        for _ in 0..3000 {
            let c = ["send", "send", "send", "deliver", "publish", "flush", "flush", "drain", "sleep", "woke"]
                [rng(10) as usize];
            for _ in 0..if c == "send" { 1 + rng(slots as u64) } else { 1 } {
                script += c;
                script += "\n";
                match c {
                    "send" => {
                        let ok = a.outbox.send(1, ids.next().unwrap()).is_ok();
                        seen[0] += u64::from(!ok);
                        writeln!(want, "{}", u8::from(ok)).unwrap();
                    }
                    "deliver" => a.outbox.deliver(1, ids.next().unwrap()),
                    "publish" => a.outbox.publish(1),
                    "flush" => {
                        let mut woken = 0;
                        let queued = a.outbox.flush(|_| woken += 1);
                        seen[1] += woken;
                        seen[3] += u64::from(queued);
                        writeln!(want, "{woken} {} {}", u8::from(queued), a.outbox.overflow_queued()).unwrap();
                    }
                    "drain" => {
                        let got = drained(&mut b, batch);
                        seen[4] += got.len() as u64;
                        writeln!(want, "{got:?}").unwrap();
                    }
                    "sleep" => {
                        let ok = b.inbox.going_to_sleep();
                        seen[2] += u64::from(!ok);
                        writeln!(want, "{}", u8::from(ok)).unwrap();
                    }
                    _ => b.inbox.woke(),
                }
            }
        }
        let s = a.outbox.stats(1);
        writeln!(want, "{} {} {}", s.msgs, s.full, s.refused).unwrap();
        let mut child = Command::new(&bin).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let mut stdin = child.stdin.take().unwrap();
        let feed = thread::spawn(move || stdin.write_all(script.as_bytes()));
        let out = child.wait_with_output().unwrap();
        feed.join().unwrap().unwrap();
        assert!(out.status.success());
        let got = String::from_utf8(out.stdout).unwrap();
        for (i, (g, w)) in got.lines().zip(want.lines()).enumerate() {
            assert_eq!(g, w, "seed {seed}, answer {i} (left: C++)");
        }
        assert_eq!(got.lines().count(), want.lines().count());
    }
    assert!(seen.iter().all(|&n| n > 100), "the scripts reached too little: {seen:?}");
}
