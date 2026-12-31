//! The thread that alone changes the superblock: `--checkpoint-s`, a checkpoint every so often, counted from the end of
//! the last one, and what the node is asked to become.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use snc_core::lease::Leases;
use snc_core::{Checkpointer, OpenError, Order, Replica, Shard, Team, boot_ns, now_s};

use crate::say;
use crate::worker::Desk;

/// What RESOURCES says of the checkpoints.
#[derive(Default)]
pub struct Timed {
    pub running: AtomicBool,
    pub done: AtomicU64,
}

pub struct Desks(pub Arc<[Desk]>);

impl Team for Desks {
    fn each<R: Send + 'static>(&self, f: impl Fn(&mut Shard) -> R + Clone + Send + 'static) -> Vec<R> {
        let ask = |d: &Desk| {
            let ((tx, rx), f) = (channel(), f.clone());
            d.post(move |s| drop(tx.send(f(&mut s.shard))));
            rx
        };
        let all: Vec<_> = self.0.iter().map(ask).collect();
        all.iter().map(|rx| rx.recv().expect("a shard thread")).collect()
    }
}

pub struct Control {
    pub ckpt: Checkpointer,
    pub every: Option<Duration>,
    pub session_ttl_s: u32,
    pub desks: Desks,
    pub timed: Arc<Timed>,
    pub leases: Leases,
    /// The standby of what is a standby now.
    pub replica: Option<Replica>,
}

pub struct Running {
    orders: Sender<Order>,
    thread: JoinHandle<()>,
}

impl Running {
    /// What is under way ends first.
    pub fn stop(self) {
        let _ = self.orders.send(Order::Stop);
        let _ = self.thread.join();
    }
}

impl Control {
    pub fn start(mut self) -> Running {
        let asked = self.ckpt.asked.take().expect("the only thread");
        let orders = self.ckpt.orders();
        let thread = thread::spawn(move || {
            // No session expires before clients had that long to come back to this primary.
            let ttl = u64::from(self.session_ttl_s) * 1_000_000_000;
            let mut expire_from = boot_ns() + ttl;
            let mut last = Instant::now();
            loop {
                let order = match self.every {
                    Some(every) => asked.recv_timeout((last + every).saturating_duration_since(Instant::now())),
                    None => asked.recv().map_err(|_| RecvTimeoutError::Disconnected),
                };
                match order {
                    Ok(Order::Stop) | Err(RecvTimeoutError::Disconnected) => return,
                    Ok(Order::Adopt(term)) => self.ckpt.adopt(term, &self.desks),
                    Ok(Order::Promote) => {
                        if self.promote() {
                            expire_from = boot_ns() + ttl;
                        }
                    }
                    Err(RecvTimeoutError::Timeout) => {
                        self.checkpoint(ttl != 0 && boot_ns() >= expire_from);
                        last = Instant::now();
                    }
                }
            }
        });
        Running { orders, thread }
    }

    fn promote(&mut self) -> bool {
        if !self.ckpt.is_standby() {
            return false; // asked twice
        }
        match self.ckpt.promote(&self.leases, self.replica.clone(), &self.desks) {
            Ok(took) => {
                say(format_args!("promoted to primary: term {}, in {:.3}s", self.ckpt.term(), took.as_secs_f64()));
                true
            }
            Err(OpenError::Unsupported(why) | OpenError::Lease(why)) => {
                say(format_args!("promote refused: {why}"));
                false
            }
            Err(e) => {
                say(format_args!("promote refused: {e:?}"));
                false
            }
        }
    }

    fn checkpoint(&mut self, expire: bool) {
        self.timed.running.store(true, Relaxed);
        let from = Instant::now();
        let (now_s, ttl_s) = (expire.then(now_s), self.session_ttl_s);
        let (objects, deleted) = self.ckpt.take(|at, done| {
            for d in self.desks.0.iter() {
                let (at, done) = (at.clone(), done.clone());
                d.post(move |s| {
                    if let Some(now_s) = now_s {
                        s.shard.expire_sessions(now_s, ttl_s);
                    }
                    s.shard.begin_checkpoint(&at, done);
                });
            }
        });
        self.timed.running.store(false, Relaxed);
        self.timed.done.fetch_add(1, Relaxed);
        say(format_args!(
            "checkpoint: {objects} objects in {:.2}s, {deleted} WAL segments deleted",
            from.elapsed().as_secs_f64()
        ));
    }
}
