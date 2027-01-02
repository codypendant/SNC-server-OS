//! A standby takes on its primary's term, or its place (docs/REPLICATION.md; src/core/engine.cpp, adopt_term and
//! promote). Both run where the checkpoints are taken, so neither ever runs beside one.

use std::sync::Arc;
use std::sync::atomic::Ordering::{Relaxed, Release, SeqCst};
use std::sync::mpsc::Sender;
use std::thread;
use std::time::{Duration, Instant};

use crate::ckpt::Checkpointer;
use crate::cluster::Map;
use crate::lease::Leases;
use crate::node;
use crate::placement::Move;
use crate::sender::Replica;
use crate::shard::{OpenError, Shard, one_copy, refuse_counter};
use crate::space;
use crate::sys::boot_ns;
use crate::wal::fatal;

/// What the thread of the checkpoints is asked to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    /// Take on this term of a primary.
    Adopt(u64),
    /// Become the primary of `term`; 0: a signal, which names none. `force`: without the proof that nothing is lost.
    Promote {
        term: u64,
        force: bool,
    },
    Stop,
}

/// The shards of a space that threads serve.
pub trait Team {
    /// Has each shard do that between two of its turns, all at once, and waits for them.
    fn each<R: Send + 'static>(&self, f: impl Fn(&mut Shard) -> R + Clone + Send + 'static) -> Vec<R>;
}

/// No shard sends anything again by a newer map before all of them go by it (AFR-G-38).
pub fn adopt_map(team: &impl Team, map: &Arc<Map>) {
    let map = map.clone();
    team.each(move |s| s.set_map(map.clone()));
    team.each(Shard::map_changed);
}

impl Checkpointer {
    pub fn is_standby(&self) -> bool {
        self.progress.standby.load(Relaxed)
    }

    pub fn term(&self) -> u64 {
        self.sb.term
    }

    pub fn orders(&self) -> Sender<Order> {
        self.line.orders.clone()
    }

    /// Every shard has left the older primary before any answers the new one (AFR-R-60).
    pub fn adopt(&mut self, term: u64, team: &impl Team) {
        if !self.is_standby() || term <= self.sb.term {
            return;
        }
        let was = std::mem::replace(&mut self.sb.term, term);
        space::write(&self.dir, &mut self.sb).unwrap_or_else(|e| fatal("taking on a term", e));
        self.progress.seeds.open(self.sb);
        team.each(move |s| s.adopt_term(term));
        self.progress.term.store(term, Release);
        team.each(|_| ()); // the primary's question waits there
        eprintln!("snc: standby: adopted its primary's term {term} (was {was})");
    }

    /// Has a standby become the primary of the next term, with `to` as its own standby. Refused, it stays a standby, one
    /// that follows nobody until it starts again if that is for an ID in the block. `leaving` has every shard take the
    /// newest map there is, and says which move takes a slot from this group; None: nobody answered.
    pub fn promote(
        &mut self,
        leases: &Leases,
        to: Option<Replica>,
        team: &impl Team,
        leaving: impl FnOnce() -> Option<Option<Move>>,
    ) -> Result<Duration, OpenError> {
        self.progress.promoting.store(true, SeqCst); // before the map is read: whoever moves a slot looks for it after
        let done = self.become_primary(leases, to, team, leaving);
        self.progress.promoting.store(false, Release);
        done
    }

    fn become_primary(
        &mut self,
        leases: &Leases,
        to: Option<Replica>,
        team: &impl Team,
        leaving: impl FnOnce() -> Option<Option<Move>>,
    ) -> Result<Duration, OpenError> {
        let (from, was) = (Instant::now(), self.sb.term);
        let refuse = |why: &str| Err(OpenError::Unsupported(format!("promote: {why}")));
        let Some(term) = was.checked_add(1).filter(|&t| t != u64::MAX) else {
            return refuse(&format!("term {} is not the one after this node's, {was}", u64::MAX));
        };
        refuse_counter(&self.sb)?;
        if !space::both_copies(&self.dir)? {
            return Err(one_copy(&self.dir));
        }
        let Some(leaving) = leaving() else {
            return refuse("no linearizable placement read (start barrier)");
        };
        if !self.line.known.lock().unwrap().verified {
            return refuse(
                "this standby never verified its lease authority with a primary (no handshake or seed): not promoted",
            );
        }
        let block = leases.take(self.shards.into(), &self.sb)?; // without one, nothing has changed yet
        team.each(move |s| s.leave_primary(term));
        let settle = || {
            while !team.each(|s| s.settled()).into_iter().all(|yes| yes) {
                thread::sleep(Duration::from_micros(200));
            }
        };
        settle();
        // The old primary may serve as long as it was last let.
        let until = team.each(|s| s.granted()).into_iter().max().unwrap_or(0);
        while let left @ 1.. = until.saturating_sub(boot_ns()) {
            thread::sleep(Duration::from_nanos(left));
        }
        const DOING: &str = "a promotion";
        let mut known = self.line.known.lock().unwrap();
        if known.history.is_none() {
            let id = space::random_uuid().unwrap_or_else(|e| fatal(DOING, e));
            node::write_history(&self.dir, &(id, Vec::new())).unwrap_or_else(|e| fatal(DOING, e));
            known.history = Some(id);
        }
        drop(known);
        if team.each(|s| s.max_lease()).into_iter().any(|l| l >= block.lo) {
            return refuse("a replicated ID is in the fresh lease block");
        }
        self.sb.hold(block, self.shards);
        self.sb.term = term;
        space::write(&self.dir, &mut self.sb).unwrap_or_else(|e| fatal(DOING, e));
        self.progress.seeds.open(self.sb);
        // The witnesses chose it, and hold NOT READY of this term.
        self.progress.record.name(term);
        self.progress.record.alone(term, true);
        // A transfer that is resumed reaches other shards, so none is before each keeps its log as a primary does.
        team.each(move |s| s.lead(term, block, to.clone()));
        if let Some(m) = leaving {
            team.each(move |s| s.reseal(&m));
            settle();
        }
        if let Some(halt) = self.halt {
            halt.here();
        }
        node::write_role(&self.dir, false).unwrap_or_else(|e| fatal(DOING, e));
        self.progress.term.store(term, Release);
        *self.progress.block.lock().unwrap() = (block.lo, block.hi);
        self.progress.lineage.store(block.authority, Relaxed);
        team.each(|s| s.serve());
        self.progress.standby.store(false, Release);
        eprintln!("snc: start barrier done: serving as a primary");
        Ok(from.elapsed())
    }
}
