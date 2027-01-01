//! The thread that alone changes the superblock: `--checkpoint-s`, a checkpoint every so often, counted from the end of
//! the last one, and what the node is asked to become.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use snc_core::lease::Leases;
use snc_core::trace::Caller;
use snc_core::{Checkpointer, OpenError, Order, Replica, Shard, Team, boot_ns, now_s};

use crate::plane::Plane;
use crate::say;
use crate::witnesses::{PATIENCE, Witnesses};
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

pub const UNPROVEN: &str = "unproven: no primary of this term proved this standby in this process";

/// Whether a primary of this term has shown this process that every shard here holds all that has an OK.
pub fn is_proven(desks: &Desks) -> bool {
    desks.each(|s| s.link().is_some_and(|l| l.proven)).into_iter().all(|yes| yes)
}

pub struct Control {
    pub ckpt: Checkpointer,
    pub every: Option<Duration>,
    pub session_ttl_s: u32,
    pub desks: Desks,
    pub timed: Arc<Timed>,
    pub leases: Leases,
    pub plane: Option<Arc<Plane>>,
    /// The standby of what is a standby now.
    pub replica: Option<Replica>,
    pub witnesses: Option<Witnesses>,
    /// The term it last said it does not take.
    pub refused: Option<u64>,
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
                    Ok(Order::Promote { term, force }) => {
                        if self.promote(term, force) {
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

    /// Whatever was true when it was asked, this is where it counts.
    fn may_promote(&self, who: &Witnesses, term: u64, force: bool) -> Result<(), String> {
        if term == 0 {
            return Err("SIGUSR1 without an accepted PROMOTE request".into());
        }
        if term != self.ckpt.term() + 1 {
            return Err(format!("term {term} is not this node's term + 1"));
        }
        if !force && !is_proven(&self.desks) {
            return Err(UNPROVEN.into());
        }
        let n = who.record(PATIENCE)?;
        let here = n.here && n.space == who.space && n.term == term;
        here.then_some(()).ok_or_else(|| format!("the witnesses do not name this node primary at term {term}"))
    }

    fn promote(&mut self, term: u64, force: bool) -> bool {
        if !self.ckpt.is_standby() {
            return false; // asked twice
        }
        if let Some(who) = &self.witnesses {
            if let Err(why) = self.may_promote(who, term, force) {
                if self.refused.replace(term) != Some(term) {
                    say(format_args!("promote refused: {why}"));
                }
                return false;
            }
            if force {
                say(format_args!(
                    "PROMOTE FORCE: promoting to term {term} without proof; acknowledged writes may be lost"
                ));
            }
        }
        let _caller = Caller::enter("promote");
        let leaving = || self.plane.as_ref().map_or(Some(None), |p| p.leaving());
        match self.ckpt.promote(&self.leases, self.replica.clone(), &self.desks, leaving) {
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
