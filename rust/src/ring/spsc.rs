//! A bounded queue between one producer thread and one consumer thread.
//!
//! Invariant behind every `unsafe` here: indexes only grow, and `head <= tail <= head + slots`. The slots in the shared
//! `head..tail` belong to the consumer, all others to the producer. A slot changes sides only by a Release store of
//! the shared index, which the other side reads with Acquire. The slots that hold a value are those from the consumer's
//! own `head` to the producer's own `tail`.
#![allow(unsafe_code)]

use super::sync::{Arc, AtomicUsize, Line, UnsafeCell};
use std::mem::MaybeUninit;
use std::sync::atomic::Ordering::{Acquire, Relaxed, Release};

struct Ring<T> {
    tail: Line<AtomicUsize>,
    head: Line<AtomicUsize>,
    slots: Box<[UnsafeCell<MaybeUninit<T>>]>,
}

// SAFETY: a slot is accessed only by the side it belongs to, and a value crosses threads by being moved.
unsafe impl<T: Send> Sync for Ring<T> {}

impl<T> Ring<T> {
    fn slot(&self, at: usize) -> &UnsafeCell<MaybeUninit<T>> {
        &self.slots[at & (self.slots.len() - 1)]
    }
}

impl<T> Drop for Ring<T> {
    fn drop(&mut self) {
        // Both sides are gone: the consumer stored its index after every drain, the producer when it was dropped.
        let mut head = self.head.0.load(Relaxed);
        while head != self.tail.0.load(Relaxed) {
            // SAFETY: slots in `head..tail` hold a value, and nothing else can reach them.
            self.slot(head).with_mut(|p| unsafe { (*p).assume_init_drop() });
            head = head.wrapping_add(1);
        }
    }
}

pub struct Producer<T> {
    ring: Arc<Ring<T>>,
    tail: usize,
    published: usize,
    head_seen: usize,
}

pub struct Consumer<T> {
    ring: Arc<Ring<T>>,
    head: usize,
}

/// `slots` is a power of two.
pub fn ring<T: Send>(slots: usize) -> (Producer<T>, Consumer<T>) {
    assert!(slots >= 2 && slots.is_power_of_two(), "ring slots must be a power of two");
    let ring = Arc::new(Ring {
        tail: Line(AtomicUsize::new(0)),
        head: Line(AtomicUsize::new(0)),
        slots: (0..slots).map(|_| UnsafeCell::new(MaybeUninit::uninit())).collect(),
    });
    (Producer { ring: ring.clone(), tail: 0, published: 0, head_seen: 0 }, Consumer { ring, head: 0 })
}

impl<T> Producer<T> {
    pub fn has_room(&mut self) -> bool {
        if self.tail.wrapping_sub(self.head_seen) == self.ring.slots.len() {
            self.head_seen = self.ring.head.0.load(Acquire);
        }
        self.tail.wrapping_sub(self.head_seen) != self.ring.slots.len()
    }

    /// The consumer sees the value after `publish`.
    pub fn push(&mut self, v: T) -> Result<(), T> {
        if !self.has_room() {
            return Err(v);
        }
        // SAFETY: `tail` is less than `slots` ahead of a head the consumer released, so the slot is ours and empty.
        self.ring.slot(self.tail).with_mut(|p| unsafe { (*p).write(v) });
        self.tail = self.tail.wrapping_add(1);
        Ok(())
    }

    /// True if values became visible.
    pub fn publish(&mut self) -> bool {
        if self.tail == self.published {
            return false;
        }
        self.ring.tail.0.store(self.tail, Release);
        self.published = self.tail;
        true
    }
}

impl<T> Drop for Producer<T> {
    fn drop(&mut self) {
        self.publish();
    }
}

impl<T> Consumer<T> {
    pub fn is_empty(&self) -> bool {
        self.ring.tail.0.load(Relaxed) == self.head
    }

    /// Hands over up to `max` of the values visible at the call. The producer gets their slots back at the end.
    pub fn drain(&mut self, max: usize, mut f: impl FnMut(T)) -> bool {
        let n = self.ring.tail.0.load(Acquire).wrapping_sub(self.head).min(max);
        if n == 0 {
            return false;
        }
        let read = GiveBack(self);
        for _ in 0..n {
            // SAFETY: the slot is below a tail the producer released, so it holds a value and is ours. `head` moves
            // past it before `f` can panic, so the value is read once.
            let v = read.0.ring.slot(read.0.head).with_mut(|p| unsafe { (*p).assume_init_read() });
            read.0.head = read.0.head.wrapping_add(1);
            f(v);
        }
        true
    }
}

/// Gives the slots read back to the producer, also when a handler panics.
struct GiveBack<'a, T>(&'a mut Consumer<T>);

impl<T> Drop for GiveBack<'_, T> {
    fn drop(&mut self) {
        self.0.ring.head.0.store(self.0.head, Release);
    }
}
