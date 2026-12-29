//! `--checkpoint-s`: a checkpoint every so often, counted from the end of the last one, on a thread of its own.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use snc_core::Checkpointer;

use crate::worker::Desk;

/// What RESOURCES says of them.
#[derive(Default)]
pub struct Progress {
    pub running: AtomicBool,
    pub done: AtomicU64,
}

pub struct Periodic {
    stop: Sender<()>,
    thread: JoinHandle<()>,
}

impl Periodic {
    pub fn start(mut ckpt: Checkpointer, every: Duration, desks: Arc<[Desk]>, progress: Arc<Progress>) -> Periodic {
        let (stop, stopped): (_, Receiver<()>) = channel();
        let thread = thread::spawn(move || {
            while stopped.recv_timeout(every) == Err(RecvTimeoutError::Timeout) {
                progress.running.store(true, Relaxed);
                let from = Instant::now();
                let (objects, deleted) = ckpt.take(|at, done| {
                    for d in desks.iter() {
                        let (at, done) = (at.clone(), done.clone());
                        d.post(move |s| s.shard.begin_checkpoint(&at, done));
                    }
                });
                progress.running.store(false, Relaxed);
                progress.done.fetch_add(1, Relaxed);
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
