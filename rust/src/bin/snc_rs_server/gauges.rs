//! What each shard publishes for HEALTH and GAUGES (include/snc/gauges.h), read without waiting for it.

use std::fmt::Write;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

pub const PUBLISH: Duration = Duration::from_micros(50);

/// Every gauge of the C++ engine, in its order. One that is not in `Live` belongs to what is not built yet and reads 0.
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

macro_rules! live {
    ($($name:ident)*) => {
        #[derive(Default)]
        pub struct Live {
            $(pub $name: u64,)*
        }

        const LIVE: &[&str] = &[$(stringify!($name)),*];

        impl Live {
            fn values(&self) -> [u64; LIVE.len()] {
                [$(self.$name),*]
            }
        }
    };
}

live! {
    refused_ring refused_waiter refused_wal_buffer waiters_now waiters_peak waiter_bytes_now waiter_bytes_peak
    wal_present wal_direct wal_active_bytes_now wal_active_bytes_peak wal_buffer_cap_bytes wal_next_lsn wal_durable_lsn
    wal_undurable wal_flushes wal_flush_ewma_us wal_flush_max_us wal_flush_since_ns refused_pending pending_now
    pending_peak published_ns
}

/// Nanoseconds since the first call, never 0.
pub fn now_ns() -> u64 {
    at_ns(Instant::now())
}

pub fn at_ns(t: Instant) -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    t.saturating_duration_since(*START.get_or_init(Instant::now)).as_nanos() as u64 + 1
}

/// One shard's published values: a seqlock with one writer. The orders and why they suffice are those of C++'s
/// `ShardGauges`.
#[derive(Default)]
#[repr(align(64))]
pub struct Board {
    seq: AtomicU64,
    values: [AtomicU64; LIVE.len()],
    /// When the shard last published or woke; 0 while it sleeps.
    seen: AtomicU64,
}

impl Board {
    /// By its shard only.
    pub fn publish(&self, live: &Live) {
        let s = self.seq.load(Ordering::Relaxed);
        self.seq.store(s + 1, Ordering::Release);
        for (to, v) in self.values.iter().zip(live.values()) {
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

    /// One generation of the values, and whether it is whole: the shard may publish during every try.
    fn read(&self) -> ([u64; LIVE.len()], bool) {
        let mut out = [0; LIVE.len()];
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
            for (to, v) in out.iter_mut().zip(&self.values) {
                *to = v.load(Ordering::Acquire);
            }
            if self.seq.load(Ordering::Acquire) == s {
                return (out, true);
            }
        }
        (out, false)
    }

    /// Appends ` s<shard>.<name>=<value>` for every gauge, and what C++ works out from them.
    pub fn print(&self, shard: usize, out: &mut String) {
        let (v, whole) = self.read();
        let of = |name| LIVE.iter().position(|l| *l == name).map_or(0, |i| v[i]);
        for name in NAMES.split_whitespace() {
            let _ = write!(out, " s{shard}.{name}={}", of(name));
        }
        let flush_ms = match of("wal_flush_since_ns") {
            0 => 0,
            t => now_ns().saturating_sub(t),
        };
        // Without checkpoints a start replays the log from its first record.
        let start = of("wal_present");
        let replay = of("wal_next_lsn").saturating_sub(1);
        let _ = write!(
            out,
            " s{shard}.ckpt_phase_name=idle s{shard}.ckpt_age_ms=0 s{shard}.ckpt_phase_age_ms=0 \
             s{shard}.wal_flush_age_ms={flush_ms} s{shard}.committed_start_lsn={start} \
             s{shard}.wal_replay_records={replay} s{shard}.consistent={}",
            u8::from(whole)
        );
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::Ordering::Relaxed;

    use super::*;

    #[test]
    fn the_live_gauges_are_among_the_names() {
        assert!(LIVE.iter().all(|l| NAMES.split_whitespace().filter(|n| n == l).count() == 1));
    }

    #[test]
    fn a_reader_gets_one_whole_generation() {
        let b = Board::default();
        let publish = |n| {
            let (waiters_now, wal_next_lsn) = (n, n);
            b.publish(&Live { waiters_now, wal_next_lsn, pending_peak: n, published_ns: n, ..Live::default() });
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
            let writer = t.spawn(|| (1..).take_while(more).for_each(publish));
            while !writer.is_finished() {
                let (v, ok) = b.read();
                if ok {
                    let mut set = v.iter().filter(|v| **v != 0);
                    let first = set.next().unwrap();
                    assert!(set.clone().count() == 3 && set.all(|v| v == first), "{v:?}");
                    whole.fetch_add(1, Relaxed);
                }
            }
            assert!(whole.load(Relaxed) > 100, "{whole:?}");
        });
    }
}
