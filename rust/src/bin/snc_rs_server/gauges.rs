//! What each shard publishes for HEALTH and GAUGES (include/snc/gauges.h), read without waiting for it.

use std::fmt::Write;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::Duration;

use snc_core::clock::now_ns;
use snc_core::{IntakeGauges, LinkGauges, PartGauges, Progress};

pub const PUBLISH: Duration = Duration::from_micros(50);

/// Every gauge of the C++ engine, in its order. One that no shard publishes belongs to what is not built yet and reads 0.
const NAMES: &str = "
    refused_followup refused_ring refused_waiter refused_wal_buffer gather_overloaded waiters_now waiters_peak
    waiter_bytes_now waiter_bytes_peak emits_now emits_peak wal_present wal_direct wal_active_bytes_now
    wal_active_bytes_peak wal_buffer_cap_bytes wal_next_lsn wal_durable_lsn wal_undurable wal_flushes
    wal_flush_ewma_us wal_flush_max_us wal_flush_since_ns ckpt_phase ckpt_seq ckpt_started_ns ckpt_phase_since_ns
    ckpt_objects ckpt_bytes_issued ckpt_bytes_written ckpt_writes_inflight ckpt_writes_inflight_peak
    ckpt_last_snapshot_us ckpt_last_walk_us ckpt_last_drain_us ckpt_last_durable_wait_us ckpt_last_sync_us
    ckpt_last_total_us ckpt_last_result ckpt_completed refused_pending pending_now pending_peak refused_replay
    ckpt_pacing ckpt_walk_budget_ns ckpt_mode ckpt_pressure ckpt_age_state ckpt_past_target ckpt_past_target_count
    ckpt_degraded_count ckpt_target_ms ckpt_max_age_ms ckpt_walk_total ckpt_walk_done ckpt_walk_steps
    ckpt_catchup_steps ckpt_step_max_ns ckpt_step_max_objects ckpt_wal_baseline_us ckpt_io_dsync ckpt_window
    ckpt_window_full ckpt_final_pending ckpt_window_full_steps ckpt_chunks ckpt_buf_bytes ckpt_buf_bytes_peak
    ckpt_write_lat_last_us ckpt_write_lat_ewma_us ckpt_write_lat_max_us ckpt_write_lat_lt1ms ckpt_write_lat_lt10ms
    ckpt_write_lat_lt100ms ckpt_write_lat_ge100ms ckpt_sync_writes ckpt_sync_writes_total ckpt_sync_tokens
    ckpt_sync_state ckpt_token_wait_since_ns ckpt_token_wait_last_us ckpt_token_wait_max_us ckpt_token_wait_ewma_us
    ckpt_token_acquired ckpt_token_ticket intake_wal_gate intake_wal_cap_bytes intake_need_bytes intake_window
    intake_exchange_gate intake_exchange_budget intake_owner_gate intake_link_hold_max intake_gate_open intake_gated
    intake_refused_exchange intake_refused_owner intake_exchanges_live intake_exchanges_live_peak
    intake_exchanges_started intake_exchanges_ended intake_staged_now intake_staged_peak intake_window_outstanding
    intake_window_waits intake_link_held_now intake_link_held_peak intake_link_paused intake_link_pauses
    intake_resume_active intake_resume_owed intake_resume_passes intake_resume_triggers intake_resume_coalesced
    intake_resume_restarts intake_resume_objects xnode_accounting xnode_hb_ms xnode_dead_ms xnode_release_ms
    xnode_block_ms xnode_incarnation xnode_highest_incarnation xnode_remote_live xnode_debt xnode_held_for_peers
    xnode_end_owed xnode_links_unbound xnode_links_bound xnode_entries xnode_entries_quarantined xnode_entry_slots
    xnode_blocked xnode_left xnode_bindings xnode_identified xnode_bind_mismatch xnode_syncs_sent xnode_syncs_exact
    xnode_syncs_stale xnode_sync_correction xnode_sync_r_anomalies xnode_ends_sent xnode_end_items_sent
    xnode_ends_received xnode_end_items_received xnode_replies_pushed xnode_replies_returned xnode_dispositions
    xnode_stale_tags xnode_end_underflow xnode_held_underflow xnode_debt_increases xnode_quarantines xnode_q_in_down
    xnode_q_blocked xnode_q_not_bound xnode_quarantine_out_resets xnode_retirements xnode_retire_purged
    xnode_drops_to_resume xnode_tag_drops xnode_handoff_drops xnode_reply_drops xnode_unbound_purged xnode_uncounted
    xnode_ignored_frames xnode_heartbeats_sent xnode_silence_closes xnode_out_resets xnode_steers xnode_fenced
    xnode_m_conflicts xnode_block_leaves xnode_rejoins link_version_refusals link_accounting_refusals index_pending
    published_ns
";

snc_core::gauges! {
    Live: refused_followup refused_ring gather_overloaded index_pending refused_waiter refused_replay refused_wal_buffer waiters_now waiters_peak waiter_bytes_now waiter_bytes_peak
    wal_present wal_direct wal_active_bytes_now wal_active_bytes_peak wal_buffer_cap_bytes wal_next_lsn wal_durable_lsn
    wal_undurable wal_flushes wal_flush_ewma_us wal_flush_max_us wal_flush_since_ns refused_pending pending_now
    pending_peak published_ns
}

fn all(
    live: &Live,
    part: &PartGauges,
    intake: &IntakeGauges,
    links: &LinkGauges,
) -> impl Iterator<Item = (&'static str, u64)> {
    live.each().chain(part.each()).chain(intake.each()).chain(links.each())
}

fn none() -> Vec<(&'static str, u64)> {
    all(&Live::default(), &PartGauges::default(), &IntakeGauges::default(), &LinkGauges::default()).collect()
}

/// One shard's published values: a seqlock with one writer. The orders and why they suffice are those of C++'s
/// `ShardGauges`.
#[repr(align(64))]
pub struct Board {
    seq: AtomicU64,
    values: Vec<(&'static str, AtomicU64)>,
    /// When the shard last published or woke; 0 while it sleeps.
    seen: AtomicU64,
}

impl Default for Board {
    fn default() -> Board {
        let values = none().into_iter().map(|(name, v)| (name, v.into())).collect();
        Board { seq: AtomicU64::new(0), values, seen: AtomicU64::new(0) }
    }
}

/// One generation of a board, and whether it is whole: the shard may have published during every try.
pub struct Snapshot {
    values: Vec<(&'static str, u64)>,
    pub whole: bool,
}

impl Snapshot {
    /// 0 for what is not built yet.
    pub fn of(&self, name: &str) -> u64 {
        self.values.iter().find(|v| v.0 == name).map_or(0, |v| v.1)
    }
}

impl Board {
    /// By its shard only.
    pub fn publish(&self, live: &Live, part: &PartGauges, intake: &IntakeGauges, links: &LinkGauges) {
        let s = self.seq.load(Ordering::Relaxed);
        self.seq.store(s + 1, Ordering::Release);
        for ((_, to), (_, v)) in self.values.iter().zip(all(live, part, intake, links)) {
            to.store(v, Ordering::Release);
        }
        self.seq.store(s + 2, Ordering::Release);
        self.awake(live.published_ns);
    }

    pub fn awake(&self, now: u64) {
        self.seen.store(now, Ordering::Relaxed);
    }

    pub fn asleep(&self) {
        self.seen.store(0, Ordering::Relaxed);
    }

    /// How long the shard has been at the same turn.
    pub fn stall_ns(&self) -> u64 {
        match self.seen.load(Ordering::Relaxed) {
            0 => 0,
            t => now_ns().saturating_sub(t),
        }
    }

    pub fn read(&self) -> Snapshot {
        let mut values = Vec::with_capacity(self.values.len());
        for attempt in 0..128 {
            match attempt {
                0 => {}
                1..64 => thread::yield_now(),
                _ => thread::sleep(Duration::from_micros(100)),
            }
            let s = self.seq.load(Ordering::Acquire);
            if !s.is_multiple_of(2) {
                continue;
            }
            values.clear();
            values.extend(self.values.iter().map(|(name, v)| (*name, v.load(Ordering::Acquire))));
            if self.seq.load(Ordering::Acquire) == s {
                return Snapshot { values, whole: true };
            }
        }
        Snapshot { values, whole: false }
    }

    /// Appends ` s<shard>.<name>=<value>` for every gauge, and what C++ works out from them. `start`: where a start now
    /// would begin to read the shard's log.
    pub fn print(&self, shard: usize, start: u64, out: &mut String) {
        let v = self.read();
        for name in NAMES.split_whitespace() {
            let _ = write!(out, " s{shard}.{name}={}", v.of(name));
        }
        let replay = if start == 0 { 0 } else { v.of("wal_next_lsn").saturating_sub(start) };
        let _ = write!(
            out,
            " s{shard}.ckpt_phase_name={} s{shard}.ckpt_age_ms={} s{shard}.ckpt_phase_age_ms={} \
             s{shard}.wal_flush_age_ms={} s{shard}.committed_start_lsn={start} s{shard}.wal_replay_records={replay} \
             s{shard}.consistent={}",
            phase_name(v.of("ckpt_phase")),
            age_ms(v.of("ckpt_started_ns")),
            age_ms(v.of("ckpt_phase_since_ns")),
            age_ms(v.of("wal_flush_since_ns")),
            u8::from(v.whole)
        );
    }
}

pub fn phase_name(phase: u64) -> &'static str {
    ["idle", "snapshot", "walk", "drain", "durable_wait", "sync"][phase as usize]
}

pub fn node_phase(p: &Progress) -> &'static str {
    ["idle", "shards", "commit", "reclaim"][p.phase.load(Ordering::Relaxed) as usize]
}

/// 0 for a `since` of 0.
pub fn age_ms(since: u64) -> u64 {
    if since == 0 { 0 } else { now_ns().saturating_sub(since) / 1_000_000 }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::Ordering::Relaxed;
    use std::time::Instant;

    use super::*;

    #[test]
    fn the_live_gauges_are_among_the_names() {
        assert!(none().into_iter().all(|(l, _)| NAMES.split_whitespace().filter(|n| *n == l).count() == 1));
    }

    #[test]
    fn values_that_are_being_published_are_shown_as_not_consistent() {
        let b = Board::default();
        for (seq, end) in [(0, "s3.consistent=1"), (1, "s3.consistent=0")] {
            let mut out = String::new();
            b.seq.store(seq, Relaxed);
            b.print(3, 0, &mut out);
            assert!(out.ends_with(end), "{out}");
        }
    }

    #[test]
    fn a_reader_gets_one_whole_generation() {
        let b = Board::default();
        let publish = |n| {
            let (waiters_now, wal_next_lsn) = (n, n);
            let live = Live { waiters_now, wal_next_lsn, pending_peak: n, published_ns: n, ..Live::default() };
            b.publish(&live, &PartGauges::default(), &IntakeGauges::default(), &LinkGauges::default());
        };
        publish(1);
        // Two million, and more where the reader had few turns.
        let (start, whole) = (Instant::now(), AtomicU64::new(0));
        let more = |n: &u64| {
            *n < 2_000_000
                || !n.is_multiple_of(1024)
                || (whole.load(Relaxed) <= 100 && start.elapsed() < Duration::from_secs(30))
        };
        thread::scope(|t| {
            let writer = t.spawn(|| {
                for n in (1..).take_while(more) {
                    publish(n);
                    if n % 1024 == 0 {
                        thread::sleep(Duration::from_micros(10)); // without a pause the reader may never see one whole
                    }
                }
            });
            while !writer.is_finished() {
                let v = b.read();
                if v.whole {
                    let mut set = v.values.iter().map(|v| v.1).filter(|v| *v != 0);
                    let first = set.next().unwrap();
                    assert!(set.clone().count() == 3 && set.all(|v| v == first), "{:?}", v.values);
                    whole.fetch_add(1, Relaxed);
                }
            }
            assert!(whole.load(Relaxed) > 100, "{whole:?}");
        });
    }
}
