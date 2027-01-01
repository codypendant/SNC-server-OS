//! One shard's part of a checkpoint, written a little in each turn of the shard and never waiting for the disk
//! (docs/S2_PACING.md, docs/S3_WRITEBACK.md, docs/S4_SYNC_TOKENS.md).

use std::collections::VecDeque;
use std::fs::OpenOptions;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;

use crate::ckpt::{self, Done, HELD, PART_MAGIC, Place, wait_while};
use crate::clock::now_ns;
use crate::id::{IdMap, ObjectId};
use crate::pacer::{self, Pacer, Signals};
use crate::shard::{BACKLOG, Object};
use crate::wal::{self, BLOCK, Writer, fatal, fault};
use crate::xxh3::Xxh3;

/// Bytes of a part that are written together.
const CHUNK: usize = 1 << 20;
/// A buffer has room for a chunk and what its last record goes past it, unless that is a large one.
const CHUNK_RESERVE: usize = CHUNK + (64 << 10);
/// Objects of a step without pacing.
const UNPACED: usize = 256;
const O_DSYNC: i32 = 0o10_000;

/// How checkpoints share the shards and the disk with the clients.
#[derive(Clone, Copy, Debug)]
pub struct CkptConfig {
    pub pacing: bool,
    /// Objects between two looks at the clock, at least 1.
    pub batch: u32,
    pub pacer: pacer::Config,
    /// Chunks a shard may have on their way to the disk, at least 1.
    pub window: u32,
    /// How many parts may do their last sync at once; 0: all.
    pub sync_tokens: u32,
}

impl Default for CkptConfig {
    fn default() -> CkptConfig {
        CkptConfig { pacing: true, batch: 16, pacer: pacer::Config::default(), window: 4, sync_tokens: 0 }
    }
}

/// A struct of counts that also tells their names, with what goes before each.
#[doc(hidden)]
#[macro_export]
macro_rules! gauges {
    ($(#[$m:meta])* $t:ident: $($name:ident)*) => {
        $crate::gauges! { $(#[$m])* $t "": $($name)* }
    };
    ($(#[$m:meta])* $t:ident $before:literal: $($name:ident)*) => {
        $(#[$m])*
        #[derive(Clone, Copy, Default, Debug)]
        pub struct $t {
            $(pub $name: u64,)*
        }

        impl $t {
            pub fn each(&self) -> impl Iterator<Item = (&'static str, u64)> {
                [$((concat!($before, stringify!($name)), self.$name)),*].into_iter()
            }
        }
    };
}

gauges! {
    /// Of the part under way; all 0 without one.
    Active: ckpt_phase ckpt_started_ns ckpt_phase_since_ns ckpt_writes_inflight ckpt_walk_budget_ns ckpt_mode
    ckpt_pressure ckpt_age_state ckpt_past_target ckpt_window_full ckpt_final_pending ckpt_buf_bytes ckpt_sync_state
    ckpt_token_wait_since_ns
}

gauges! {
    /// Of the part under way or else the last one.
    Latest: ckpt_seq ckpt_objects ckpt_bytes_issued ckpt_bytes_written ckpt_writes_inflight_peak ckpt_walk_total
    ckpt_walk_done ckpt_walk_steps ckpt_catchup_steps ckpt_step_max_ns ckpt_step_max_objects ckpt_wal_baseline_us
    ckpt_window_full_steps ckpt_chunks ckpt_buf_bytes_peak ckpt_write_lat_last_us ckpt_write_lat_ewma_us
    ckpt_write_lat_max_us ckpt_write_lat_lt1ms ckpt_write_lat_lt10ms ckpt_write_lat_lt100ms ckpt_write_lat_ge100ms
}

gauges! {
    /// Settings, counts since the start, and how long each phase of the last whole part took.
    Always: ckpt_pacing ckpt_target_ms ckpt_max_age_ms ckpt_io_dsync ckpt_window ckpt_sync_tokens ckpt_completed
    ckpt_last_result ckpt_last_snapshot_us ckpt_last_walk_us ckpt_last_drain_us ckpt_last_durable_wait_us
    ckpt_last_sync_us ckpt_last_total_us ckpt_past_target_count ckpt_degraded_count ckpt_token_wait_last_us
    ckpt_token_wait_max_us ckpt_token_wait_ewma_us ckpt_token_acquired ckpt_token_ticket
}

/// What a shard reports of its checkpoints, under the names of include/snc/gauges.h.
#[derive(Clone, Copy, Default, Debug)]
pub struct PartGauges {
    pub active: Active,
    pub latest: Latest,
    pub always: Always,
}

impl PartGauges {
    /// `first`: this start took the space's first checkpoint, before there was a shard to count it. 1 to N for the shards.
    pub(crate) fn new(c: &CkptConfig, first: Option<u64>) -> PartGauges {
        let (ticket, first) = (first.unwrap_or(0), first.is_some());
        let always = Always {
            ckpt_pacing: c.pacing.into(),
            ckpt_target_ms: c.pacer.target / 1_000_000,
            ckpt_max_age_ms: c.pacer.max_age / 1_000_000,
            ckpt_io_dsync: 1,
            ckpt_window: c.window.into(),
            ckpt_sync_tokens: c.sync_tokens.into(),
            ckpt_completed: first.into(),
            ckpt_last_result: first.into(),
            ckpt_token_acquired: first.into(),
            ckpt_token_ticket: ticket,
            ..Always::default()
        };
        PartGauges { always, latest: Latest { ckpt_seq: first.into(), ..Latest::default() }, ..PartGauges::default() }
    }

    pub fn each(&self) -> impl Iterator<Item = (&'static str, u64)> {
        self.active.each().chain(self.latest.each()).chain(self.always.each())
    }
}

/// `Active::ckpt_phase`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Snapshot = 1,
    Walk = 2,
    Drain = 3,
    DurableWait = 4,
    Sync = 5,
}

/// At most `limit` parts of a node do their last sync at once. A part takes a ticket when it could begin, and may once
/// so many before it are done that fewer than `limit` can be left: nobody waits for a lock, and nobody is passed over.
#[derive(Default, Debug)]
pub struct SyncTokens {
    /// 0: no limit.
    pub limit: u64,
    pub requests: AtomicU64,
    pub grants: AtomicU64,
    pub releases: AtomicU64,
    pub active_peak: AtomicU64,
    pub waiting_peak: AtomicU64,
    pub wait_max_us: AtomicU64,
    /// Counted around the sync itself, so a part that does not keep to the tokens shows here.
    pub inflight: AtomicU64,
    pub inflight_peak: AtomicU64,
}

impl SyncTokens {
    pub fn new(limit: u32) -> SyncTokens {
        SyncTokens { limit: limit.into(), ..SyncTokens::default() }
    }

    fn ticket(&self) -> u64 {
        let t = self.requests.fetch_add(1, Ordering::AcqRel);
        self.waiting_peak.fetch_max((t + 1).saturating_sub(self.grants.load(Ordering::Acquire)), Ordering::Relaxed);
        t
    }

    fn acquire(&self, ticket: u64) -> bool {
        if self.limit != 0 && ticket >= self.releases.load(Ordering::Acquire) + self.limit {
            return false;
        }
        let g = self.grants.fetch_add(1, Ordering::AcqRel) + 1;
        self.active_peak.fetch_max(g.saturating_sub(self.releases.load(Ordering::Acquire)), Ordering::Relaxed);
        true
    }

    fn release(&self) {
        self.releases.fetch_add(1, Ordering::AcqRel);
    }

    fn sync_begins(&self) {
        self.inflight_peak.fetch_max(self.inflight.fetch_add(1, Ordering::AcqRel) + 1, Ordering::Relaxed);
    }

    /// A part that was written before there was anyone to wait for.
    pub(crate) fn count_one(&self) {
        let t = self.ticket();
        self.acquire(t);
        self.sync_begins();
        self.inflight.fetch_sub(1, Ordering::AcqRel);
        self.release();
    }

    /// How many hold a token and how many wait for one.
    pub fn now(&self) -> (u64, u64) {
        // In this order neither passes its bound: what happens in between makes the first lower, the second higher.
        let g = self.grants.load(Ordering::Acquire);
        let (r, q) = (self.releases.load(Ordering::Acquire), self.requests.load(Ordering::Acquire));
        (g.saturating_sub(r), q.saturating_sub(g))
    }
}

enum Job {
    Write(Vec<u8>),
    Sync(Arc<SyncTokens>),
}

enum Did {
    Write(Vec<u8>),
    Sync(u64),
}

/// The thread that writes one part's file.
pub(crate) struct PartFile {
    jobs: Sender<Job>,
    did: Receiver<Did>,
}

impl PartFile {
    /// Any error ends the process, before anything names the checkpoint (C7): the one before stays in force.
    pub fn new(at: &Place, stream: u16) -> PartFile {
        let (jobs, todo) = channel();
        let (to, did) = channel();
        let at = at.clone();
        let write = move || {
            let path = at.part(stream);
            let shown = path.display();
            let mut f = fault("part-create")
                .and_then(|_| {
                    OpenOptions::new().write(true).create(true).truncate(true).custom_flags(O_DSYNC).open(&path)
                })
                .unwrap_or_else(|e| fatal(&format!("creating checkpoint part {shown}"), e));
            // The header is not part of the digest.
            let (mut head, mut digest) = (BLOCK, Xxh3::default());
            for job in todo {
                let tokens = match job {
                    Job::Write(b) => {
                        fault("part-write")
                            .and_then(|_| f.write_all(&b))
                            .unwrap_or_else(|e| fatal(&format!("writing checkpoint part {shown}"), e));
                        digest.update(&b[std::mem::take(&mut head)..]);
                        let _ = to.send(Did::Write(b)); // the shard may be gone
                        continue;
                    }
                    Job::Sync(tokens) => tokens,
                };
                tokens.sync_begins();
                fault("part-sync")
                    .and_then(|_| f.sync_all())
                    .unwrap_or_else(|e| fatal(&format!("syncing checkpoint part {shown}"), e));
                wait_while(&HELD.sync);
                tokens.inflight.fetch_sub(1, Ordering::AcqRel);
                drop((f, at)); // whoever hears of the end may open the directory again
                let _ = to.send(Did::Sync(digest.finish()));
                return;
            }
        };
        thread::Builder::new()
            .name(format!("ckpt-{stream}"))
            .spawn(write)
            .unwrap_or_else(|e| fatal("starting a checkpoint", e));
        PartFile { jobs, did }
    }

    fn give(&self, job: Job) {
        let _ = self.jobs.send(job); // the thread ends only with this or the process
    }

    /// A part without an object, once it is on disk.
    pub fn empty(self, at: &Place, stream: u16) -> Done {
        self.give(Job::Write(header(at, stream, 1)));
        self.give(Job::Sync(Arc::default()));
        let digest = self.did.iter().find_map(|d| if let Did::Sync(digest) = d { Some(digest) } else { None });
        let part = ckpt::Part { digest: digest.expect("a part's thread"), ..ckpt::Part::default() };
        Done { stream, start_lsn: 1, part }
    }
}

fn header(at: &Place, stream: u16, start_lsn: u64) -> Vec<u8> {
    let mut b = Vec::with_capacity(CHUNK_RESERVE);
    b.extend(wal::file_header(PART_MAGIC, stream, start_lsn, &at.uuid, at.seq));
    b.resize(BLOCK, 0);
    b
}

/// The objects there were when it began, each as it is when the walk comes to it. What changed since is in the log from
/// the part's start LSN on (CC-1).
pub(crate) struct PartWriter {
    stream: u16,
    start_lsn: u64,
    ids: Vec<ObjectId>,
    at: usize,
    chunk: Vec<u8>,
    /// `chunk` is full, and so is the window: nothing is visited until it is on its way.
    blocked: bool,
    file: PartFile,
    /// When each write under way was handed over, and the size of its buffer.
    writes: VecDeque<(u64, usize)>,
    /// To use again.
    /// Once all is visited: how far the log must be durable (CC-3).
    log_to: u64,
    ticket: Option<u64>,
    phase: Phase,
    /// How long each phase took.
    took: [u64; 6],
    pacer: Pacer,
    done: Sender<Done>,
}

impl PartWriter {
    /// `began`: before `ids` were collected.
    pub fn new(
        at: &Place,
        (stream, start_lsn): (u16, u64),
        ids: Vec<ObjectId>,
        began: u64,
        (c, g, wal_ewma): (&CkptConfig, &mut PartGauges, u64),
        done: Sender<Done>,
    ) -> PartWriter {
        g.active = Active { ckpt_started_ns: began, ckpt_phase_since_ns: began, ..Active::default() };
        g.latest = Latest {
            ckpt_seq: at.seq,
            ckpt_walk_total: ids.len() as u64,
            ckpt_wal_baseline_us: wal_ewma,
            ..Latest::default()
        };
        let mut p = PartWriter {
            stream,
            start_lsn,
            ids,
            at: 0,
            chunk: header(at, stream, start_lsn),
            blocked: false,
            file: PartFile::new(at, stream),
            writes: VecDeque::new(),
            log_to: 0,
            ticket: None,
            phase: Phase::Snapshot,
            took: [0; 6],
            pacer: Pacer::new(&c.pacer, began),
            done,
        };
        p.count_buffers(g);
        p.enter(Phase::Walk, g);
        p
    }

    fn enter(&mut self, next: Phase, g: &mut PartGauges) {
        let now = now_ns();
        self.took[self.phase as usize] = (now - g.active.ckpt_phase_since_ns) / 1000;
        self.phase = next;
        g.active.ckpt_phase = next as u64;
        g.active.ckpt_phase_since_ns = now;
    }

    fn count_buffers(&self, g: &mut PartGauges) {
        let writing: usize = self.writes.iter().map(|w| w.1).sum();
        g.active.ckpt_buf_bytes = (self.chunk.capacity() + writing) as u64;
        g.latest.ckpt_buf_bytes_peak = g.latest.ckpt_buf_bytes_peak.max(g.active.ckpt_buf_bytes);
        g.active.ckpt_writes_inflight = self.writes.len() as u64;
        g.latest.ckpt_writes_inflight_peak = g.latest.ckpt_writes_inflight_peak.max(self.writes.len() as u64);
    }

    /// Does what can be done now. Whether it was anything, and whether the part is over.
    pub fn step(
        &mut self,
        objects: &IdMap<Object>,
        follow_ups: u64,
        log: &Writer,
        c: &CkptConfig,
        g: &mut PartGauges,
        tokens: &Arc<SyncTokens>,
    ) -> (bool, bool) {
        let mut did = false;
        while let Ok(done) = self.file.did.try_recv() {
            did = true;
            match done {
                Did::Write(b) => self.written(b, g),
                Did::Sync(digest) => {
                    self.synced(digest, g, tokens);
                    return (true, true);
                }
            }
        }
        let now = now_ns();
        self.pace(now, log.stats().flush_ewma_us as u64, follow_ups, c, g);
        if self.phase == Phase::Walk {
            did |= self.walk(now, objects, log, c, g);
        }
        if self.phase == Phase::Drain && self.writes.is_empty() {
            self.enter(Phase::DurableWait, g);
        }
        if self.phase == Phase::DurableWait && log.durable_lsn() >= self.log_to {
            did |= self.sync(g, tokens);
        }
        (did, false)
    }

    fn pace(&mut self, now: u64, wal_ewma: u64, backlog: u64, c: &CkptConfig, g: &mut PartGauges) {
        let (past, age) = (self.pacer.past_target, self.pacer.age);
        let signals = Signals {
            now,
            wal_ewma,
            wal_baseline: g.latest.ckpt_wal_baseline_us,
            backlog,
            backlog_cap: BACKLOG,
            done: g.latest.ckpt_walk_done,
            total: g.latest.ckpt_walk_total,
        };
        self.pacer.step(&c.pacer, &signals);
        let p = &self.pacer;
        g.always.ckpt_past_target_count += u64::from(p.past_target && !past);
        g.always.ckpt_degraded_count += u64::from(p.age == pacer::Age::Degraded && age != p.age);
        g.active.ckpt_walk_budget_ns = if c.pacing { p.walk } else { 0 };
        g.active.ckpt_mode = (c.pacing && p.catch_up).into();
        g.active.ckpt_pressure = p.pressure as u64;
        g.active.ckpt_age_state = p.age as u64;
        g.active.ckpt_past_target = p.past_target.into();
    }

    fn walk(&mut self, now: u64, objects: &IdMap<Object>, log: &Writer, c: &CkptConfig, g: &mut PartGauges) -> bool {
        self.blocked = self.blocked && !self.hand_over(c, g);
        let from = self.at;
        if !self.blocked && self.at < self.ids.len() {
            let batch = if c.pacing { c.batch as usize } else { UNPACED };
            let mut t;
            loop {
                self.visit(batch, objects, c, g);
                t = now_ns();
                if self.at == self.ids.len() || self.blocked || !c.pacing || t >= now + self.pacer.walk {
                    break;
                }
            }
            let l = &mut g.latest;
            l.ckpt_walk_steps += 1;
            l.ckpt_catchup_steps += g.active.ckpt_mode;
            l.ckpt_step_max_ns = l.ckpt_step_max_ns.max(t - now);
            l.ckpt_step_max_objects = l.ckpt_step_max_objects.max((self.at - from) as u64);
            l.ckpt_walk_done = self.at as u64;
        }
        let visited = self.at == self.ids.len();
        if visited && !self.blocked {
            self.blocked = !self.hand_over(c, g);
        }
        self.count_buffers(g);
        g.latest.ckpt_window_full_steps += u64::from(self.blocked);
        g.active.ckpt_window_full = self.blocked.into();
        g.active.ckpt_final_pending = (self.blocked && visited).into();
        if visited && !self.blocked {
            self.ids = Vec::new();
            self.log_to = log.next_lsn() - 1;
            self.enter(Phase::Drain, g);
        }
        self.at > from || self.phase != Phase::Walk
    }

    fn visit(&mut self, n: usize, objects: &IdMap<Object>, c: &CkptConfig, g: &mut PartGauges) {
        for _ in 0..n {
            let Some(id) = self.ids.get(self.at) else { return };
            self.at += 1;
            // Deleted since: the log from the start LSN on says so too.
            let Some(r) = objects.get(id).and_then(|o| o.image(*id)) else { continue };
            let at = self.chunk.len();
            let end = at + wal::record_size(r.payload.len());
            if self.chunk.capacity() < end {
                self.chunk.reserve_exact(end.max(CHUNK_RESERVE) - at);
            }
            self.chunk.resize(end, 0);
            wal::encode(&r, &mut self.chunk[at..]);
            g.latest.ckpt_objects += 1;
            if end >= CHUNK && !self.hand_over(c, g) {
                self.blocked = true;
                return;
            }
        }
    }

    /// Gives the chunk to the file, unless the window is full.
    fn hand_over(&mut self, c: &CkptConfig, g: &mut PartGauges) -> bool {
        if self.chunk.is_empty() {
            return true;
        }
        if self.writes.len() >= c.window as usize {
            return false;
        }
        self.writes.push_back((now_ns(), self.chunk.capacity()));
        g.latest.ckpt_chunks += 1;
        g.latest.ckpt_bytes_issued += self.chunk.len() as u64;
        self.file.give(Job::Write(std::mem::take(&mut self.chunk)));
        self.count_buffers(g);
        true
    }

    fn written(&mut self, b: Vec<u8>, g: &mut PartGauges) {
        let (since, _) = self.writes.pop_front().expect("a write under way");
        let us = (now_ns() - since) / 1000;
        let l = &mut g.latest;
        l.ckpt_bytes_written += b.len() as u64;
        l.ckpt_write_lat_last_us = us;
        l.ckpt_write_lat_ewma_us = ewma(l.ckpt_write_lat_ewma_us, us);
        l.ckpt_write_lat_max_us = l.ckpt_write_lat_max_us.max(us);
        *match us {
            0..1_000 => &mut l.ckpt_write_lat_lt1ms,
            1_000..10_000 => &mut l.ckpt_write_lat_lt10ms,
            10_000..100_000 => &mut l.ckpt_write_lat_lt100ms,
            _ => &mut l.ckpt_write_lat_ge100ms,
        } += 1;
        self.count_buffers(g);
    }

    /// Begins the last sync once it is this part's turn.
    fn sync(&mut self, g: &mut PartGauges, tokens: &Arc<SyncTokens>) -> bool {
        let now = now_ns();
        let ticket = *self.ticket.get_or_insert_with(|| {
            let t = tokens.ticket();
            g.active.ckpt_token_wait_since_ns = now;
            g.active.ckpt_sync_state = 1;
            g.always.ckpt_token_ticket = t + 1;
            t
        });
        if !tokens.acquire(ticket) {
            return false;
        }
        let (since, a) = (g.active.ckpt_token_wait_since_ns, &mut g.always);
        let us = (now - since) / 1000;
        a.ckpt_token_wait_last_us = us;
        a.ckpt_token_wait_max_us = a.ckpt_token_wait_max_us.max(us);
        a.ckpt_token_wait_ewma_us = ewma(a.ckpt_token_wait_ewma_us, us);
        a.ckpt_token_acquired += 1;
        tokens.wait_max_us.fetch_max(us, Ordering::Relaxed);
        let log_wait = (since - g.active.ckpt_phase_since_ns) / 1000;
        self.enter(Phase::Sync, g);
        self.took[Phase::DurableWait as usize] = log_wait;
        g.active.ckpt_token_wait_since_ns = 0;
        g.active.ckpt_sync_state = 2;
        self.file.give(Job::Sync(tokens.clone()));
        true
    }

    fn synced(&mut self, digest: u64, g: &mut PartGauges, tokens: &SyncTokens) {
        tokens.release();
        let now = now_ns();
        let a = &mut g.always;
        a.ckpt_last_snapshot_us = self.took[Phase::Snapshot as usize];
        a.ckpt_last_walk_us = self.took[Phase::Walk as usize];
        a.ckpt_last_drain_us = self.took[Phase::Drain as usize];
        a.ckpt_last_durable_wait_us = self.took[Phase::DurableWait as usize];
        a.ckpt_last_sync_us = (now - g.active.ckpt_phase_since_ns) / 1000;
        a.ckpt_last_total_us = (now - g.active.ckpt_started_ns) / 1000;
        a.ckpt_last_result = 1;
        a.ckpt_completed += 1;
        g.active = Active::default();
        let (objects, bytes) = (g.latest.ckpt_objects, g.latest.ckpt_bytes_issued - BLOCK as u64);
        let part = ckpt::Part { objects, bytes, digest };
        let _ = self.done.send(Done { stream: self.stream, start_lsn: self.start_lsn, part });
    }
}

fn ewma(mean: u64, x: u64) -> u64 {
    if mean == 0 { x } else { (mean * 7 + x) / 8 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_granted_up_to_the_limit_in_the_order_of_the_tickets() {
        let t = SyncTokens::new(2);
        let all: Vec<u64> = (0..5).map(|_| t.ticket()).collect();
        let granted = |all: &[u64]| -> Vec<bool> { all.iter().map(|&k| t.acquire(k)).collect() };
        assert_eq!(granted(&all), [true, true, false, false, false]);
        assert_eq!(t.now(), (2, 3));
        t.release();
        assert_eq!(granted(&all[2..]), [true, false, false]);
        t.release();
        t.release();
        assert_eq!(granted(&all[3..]), [true, true]);
        assert_eq!((t.now(), t.active_peak.into_inner(), t.waiting_peak.into_inner()), ((2, 0), 2, 5));

        let none = SyncTokens::new(0);
        assert!((0..300).all(|_| none.acquire(none.ticket())));
    }
}
