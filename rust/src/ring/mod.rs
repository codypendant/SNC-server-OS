//! Messages between shards: one bounded ring per pair of shards, a bounded overflow behind each, and the wake-up of a
//! sleeping shard. Behaves as the C++ engine's rings (`src/native`) and request batches (`Shard::send_request`).
//!
//! A shard's loop turn: `Inbox::drain`, its own work, `Requests::end_turn`, `Outbox::flush`. It may sleep only when
//! nothing was done, `flush` returned false, and `Inbox::going_to_sleep` returned true. Refusals from `end_turn` count as
//! something done: requests issued while answering them wait for the next `end_turn`.

mod spsc;
mod sync;

use spsc::{Consumer, Producer};
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::Ordering::{Relaxed, SeqCst};
use sync::{AtomicBool, Line, fence};

pub struct Port<T> {
    pub inbox: Inbox<T>,
    pub outbox: Outbox<T>,
}

/// One port per shard. `slots` (a power of two) is the size of each ring, `overflow_limit` how many more messages
/// wait behind a full one before `Outbox::send` refuses.
pub fn mesh<T: Send>(shards: usize, slots: usize, overflow_limit: usize) -> Vec<Port<T>> {
    let asleep: Arc<[_]> = (0..shards).map(|_| Line(AtomicBool::new(false))).collect();
    let mut ports: Vec<Port<T>> = (0..shards)
        .map(|me| Port {
            inbox: Inbox { rings: Vec::new(), asleep: asleep.clone(), me },
            outbox: Outbox { lanes: Vec::new(), touched: Vec::new(), overflow_limit, asleep: asleep.clone() },
        })
        .collect();
    for src in 0..shards {
        for dst in 0..shards {
            let mut lane = None;
            if src != dst {
                let (producer, consumer) = spsc::ring(slots);
                ports[dst].inbox.rings.push(consumer);
                lane = Some(Lane {
                    ring: producer,
                    overflow: VecDeque::new(),
                    touched: false,
                    wake_due: false,
                    stats: RingStats::default(),
                });
            }
            ports[src].outbox.lanes.push(lane);
        }
    }
    ports
}

pub struct Inbox<T> {
    rings: Vec<Consumer<T>>,
    asleep: Arc<[Line<AtomicBool>]>,
    me: usize,
}

impl<T> Inbox<T> {
    /// Hands over up to `max` messages (at least 1) from each other shard, in the order that shard sent them. True if there were
    /// any.
    pub fn drain(&mut self, max: usize, mut f: impl FnMut(T)) -> bool {
        self.rings.iter_mut().fold(false, |did, r| r.drain(max, &mut f) | did)
    }

    /// Announces a sleep. False: a message is waiting, do not sleep. After true, look at every other source of work,
    /// wait for the wake-up, then call `woke`.
    #[must_use]
    pub fn going_to_sleep(&self) -> bool {
        self.asleep[self.me].0.store(true, Relaxed);
        // Pairs with the fence in `Outbox::flush`: we see the message, or its sender sees us asleep.
        fence(SeqCst);
        let idle = self.rings.iter().all(Consumer::is_empty);
        if !idle {
            self.woke();
        }
        idle
    }

    pub fn woke(&self) {
        self.asleep[self.me].0.store(false, Relaxed);
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RingStats {
    pub msgs: u64,
    /// The ring was full, or messages were already queued behind it.
    pub full: u64,
    /// The overflow was full too.
    pub refused: u64,
}

struct Lane<T> {
    ring: Producer<T>,
    overflow: VecDeque<T>,
    touched: bool,
    wake_due: bool,
    stats: RingStats,
}

/// Dropped, it wakes nobody and loses what waits behind a full ring.
pub struct Outbox<T> {
    lanes: Vec<Option<Lane<T>>>,
    touched: Vec<usize>,
    overflow_limit: usize,
    asleep: Arc<[Line<AtomicBool>]>,
}

fn lane<T>(lanes: &mut [Option<Lane<T>>], dst: usize) -> &mut Lane<T> {
    lanes[dst].as_mut().expect("a shard has no ring to itself")
}

impl<T> Outbox<T> {
    /// Refuses, and gives the message back, when the ring and its overflow are full.
    pub fn send(&mut self, dst: usize, m: T) -> Result<(), T> {
        if !self.admit(dst) {
            return Err(m);
        }
        self.put(dst, m);
        Ok(())
    }

    /// For answers. Never refused: the requests already admitted bound them.
    pub fn deliver(&mut self, dst: usize, m: T) {
        self.room(dst);
        self.put(dst, m);
    }

    /// Makes what was sent to `dst` visible now. The wake-up still waits for `flush`.
    pub fn publish(&mut self, dst: usize) {
        let l = lane(&mut self.lanes, dst);
        l.wake_due |= l.ring.publish();
    }

    /// Ends the turn: makes everything sent visible and calls `wake` for each sleeping shard that got something. True
    /// if messages still wait behind a full ring; the shard must not sleep then.
    pub fn flush(&mut self, mut wake: impl FnMut(usize)) -> bool {
        let mut due = false;
        for &dst in &self.touched {
            let l = lane(&mut self.lanes, dst);
            while l.ring.has_room()
                && let Some(m) = l.overflow.pop_front()
            {
                let _ = l.ring.push(m);
            }
            l.wake_due |= l.ring.publish();
            due |= l.wake_due;
        }
        if due {
            fence(SeqCst);
        }
        self.touched.retain(|&dst| {
            let l = lane(&mut self.lanes, dst);
            if l.wake_due && self.asleep[dst].0.load(Relaxed) {
                wake(dst);
            }
            l.wake_due = false;
            l.touched = !l.overflow.is_empty();
            l.touched
        });
        !self.touched.is_empty()
    }

    /// Messages waiting behind full rings.
    pub fn overflow_queued(&self) -> usize {
        self.lanes.iter().flatten().map(|l| l.overflow.len()).sum()
    }

    pub fn stats(&self, dst: usize) -> RingStats {
        self.lanes[dst].as_ref().map(|l| l.stats).unwrap_or_default()
    }

    fn room(&mut self, dst: usize) -> bool {
        let l = lane(&mut self.lanes, dst);
        let room = l.overflow.is_empty() && l.ring.has_room();
        l.stats.full += u64::from(!room);
        room
    }

    fn admit(&mut self, dst: usize) -> bool {
        if self.room(dst) {
            return true;
        }
        let l = lane(&mut self.lanes, dst);
        let refused = l.overflow.len() >= self.overflow_limit;
        l.stats.refused += u64::from(refused);
        !refused
    }

    fn put(&mut self, dst: usize, m: T) {
        let l = lane(&mut self.lanes, dst);
        l.stats.msgs += 1;
        if !l.overflow.is_empty() {
            l.overflow.push_back(m);
        } else if let Err(m) = l.ring.push(m) {
            l.overflow.push_back(m);
        }
        if !std::mem::replace(&mut l.touched, true) {
            self.touched.push(dst);
        }
    }
}

pub const BATCH_MAX: usize = 32;

/// The requests a shard sends. Small ones wait to travel together; one caller's requests to one shard still arrive in
/// the order of issue (AFR-G-19). Refusals are returned, never answered in here, so what a completion issues cannot
/// touch a batch being sent (AFR-R-57).
pub struct Requests<R, M> {
    /// For answers and early publishing. A request sent straight to it can overtake a waiting batch.
    pub outbox: Outbox<M>,
    batches: Vec<Vec<R>>,
    open: Vec<usize>,
    refused: Vec<R>,
    spare: Vec<Vec<R>>,
}

impl<R, M: From<R> + From<Vec<R>>> Requests<R, M> {
    pub fn new(outbox: Outbox<M>) -> Self {
        let batches = outbox.lanes.iter().map(|_| Vec::new()).collect();
        Self { outbox, batches, open: Vec::new(), refused: Vec::new(), spare: Vec::new() }
    }

    /// Sent when `BATCH_MAX` wait for `dst`, before a `direct` one to `dst`, or by `end_turn`.
    pub fn batch(&mut self, dst: usize, r: R) {
        let b = &mut self.batches[dst];
        if b.is_empty() {
            lane(&mut self.outbox.lanes, dst);
            if b.capacity() == 0 {
                *b = self.spare.pop().unwrap_or_else(|| Vec::with_capacity(BATCH_MAX));
            }
            self.open.push(dst);
        }
        b.push(r);
        if b.len() == BATCH_MAX {
            self.send_batch(dst);
        }
    }

    /// Takes the buffer of a received batch for a later one, so that no shard frees what another allocated.
    pub fn reuse(&mut self, mut batch: Vec<R>) {
        if batch.capacity() >= BATCH_MAX && self.spare.len() < self.batches.len() {
            batch.clear();
            self.spare.push(batch);
        }
    }

    /// Any other request, and each shard's query of an index lookup.
    pub fn direct(&mut self, dst: usize, r: R) {
        self.send_batch(dst);
        self.batch(dst, r);
        self.send_batch(dst);
    }

    /// Sends every waiting batch, then returns the requests the rings refused this turn. They did not run.
    #[must_use]
    pub fn end_turn(&mut self) -> Vec<R> {
        for i in 0..self.open.len() {
            self.send_batch(self.open[i]);
        }
        self.open.clear();
        std::mem::take(&mut self.refused)
    }

    fn send_batch(&mut self, dst: usize) {
        let b = &mut self.batches[dst];
        if b.is_empty() {
            return;
        }
        if !self.outbox.admit(dst) {
            self.refused.append(b);
            return;
        }
        let m = match b.len() {
            1 => M::from(b.remove(0)),
            _ => M::from(std::mem::take(b)),
        };
        self.outbox.put(dst, m);
    }
}
