//! `--checkpoint-s`: a checkpoint every so often, counted from the end of the last one, on a thread of its own.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use snc_core::{Checkpointer, boot_ns, now_s};

use crate::worker::Desk;

/// What RESOURCES says of them.
#[derive(Default)]
pub struct Timed {
    pub running: AtomicBool,
    pub done: AtomicU64,
}

pub struct Periodic {
    stop: Sender<()>,
    thread: JoinHandle<()>,
}

impl Periodic {
    pub fn start(
        mut ckpt: Checkpointer,
        every: Duration,
        session_ttl_s: u32,
        desks: Arc<[Desk]>,
        timed: Arc<Timed>,
    ) -> Periodic {
        // No session expires before clients had that long to come back to this process.
        let expire_from = boot_ns() + u64::from(session_ttl_s) * 1_000_000_000;
        let (stop, stopped): (_, Receiver<()>) = channel();
        let thread = thread::spawn(move || {
            while stopped.recv_timeout(every) == Err(RecvTimeoutError::Timeout) {
                timed.running.store(true, Relaxed);
                let from = Instant::now();
                let expire = session_ttl_s != 0 && boot_ns() >= expire_from;
                let now_s = expire.then(now_s);
                let (objects, deleted) = ckpt.take(|at, done| {
                    for d in desks.iter() {
                        let (at, done) = (at.clone(), done.clone());
                        d.post(move |s| {
                            if let Some(now_s) = now_s {
                                s.shard.expire_sessions(now_s, session_ttl_s);
                            }
                            s.shard.begin_checkpoint(&at, done);
                        });
                    }
                });
                timed.running.store(false, Relaxed);
                timed.done.fetch_add(1, Relaxed);
                crate::say(format_args!(
                    "checkpoint: {objects} objects in {:.2}s, {deleted} WAL segments deleted",
                    from.elapsed().as_secs_f64()
                ));
            }
        });
        Periodic { stop, thread }
    }

    /// One that is running ends first.
    pub fn stop(self) {
        drop(self.stop);
        let _ = self.thread.join();
    }
}
