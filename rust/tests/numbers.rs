//! Limits, defaults and waits that no shared test measures: each has the same value in both sources.

use std::fs;

const SAME: [(&str, &str, &str, &str); 26] = [
    ("src/net/conn_set.cpp", "kOutSoft = 1u << 20;", "src/conn.rs", "OUT_SOFT: usize = 1 << 20;"),
    ("src/net/conn_set.cpp", "kOutHard = 8u << 20;", "src/conn.rs", "OUT_HARD: usize = 8 << 20;"),
    ("include/snc/snc.h", "wal_segment_bytes = 64ull << 20;", "src/shard.rs", "DEFAULT_SEGMENT_BYTES: u64 = 64 << 20;"),
    ("include/snc/storage.h", "segment_bytes = 64ull << 20;", "src/shard.rs", "segment_bytes: DEFAULT_SEGMENT_BYTES,"),
    ("include/snc/snc.h", "wal_buffer_budget_bytes = 30ull << 20;", "src/shard.rs", "wal_buffer_bytes: 30 << 20,"),
    ("include/snc/snc.h", "waiter_budget_bytes = 32ull << 20;", "src/shard.rs", "waiter_bytes: 32 << 20 "),
    ("include/snc/snc.h", "pending_budget = 131072;", "src/bin/snc_rs_server/flags.rs", "pending_budget: 131_072,"),
    (
        "include/snc/snc.h",
        "group_commit_us = 50;",
        "src/bin/snc_rs_server/flags.rs",
        "group_commit: Duration::from_micros(50),",
    ),
    ("include/snc/snc.h", "io_fence_wait_ms = 120'000;", "src/shard.rs", "io_fence_wait: Duration::from_secs(120),"),
    ("src/core/storage.cpp", "std::chrono::milliseconds(10)", "src/node.rs", "sleep(Duration::from_millis(10))"),
    (
        "tools/control.h",
        "std::chrono::milliseconds(100));\n  } while (",
        "src/lease.rs",
        "sleep(Duration::from_millis(100));",
    ),
    (
        "tools/control.h",
        "authority, int wait_ms = 5000",
        "src/lease.rs",
        "let end = Instant::now() + Duration::from_secs(5);",
    ),
    ("include/snc/object_id.h", "kLeaseMask = (u64{1} << 56) - 1;", "src/lease.rs", "LEASE_END: u64 = 1 << 56;"),
    ("src/core/shard.cpp", "4 * gauges_cost_ns_", "src/bin/snc_rs_server/worker.rs", "PUBLISH.max(4 * cost)"),
    ("tools/admin_loop.h", "kHalfMax = 256;", "src/bin/snc_rs_server/admin.rs", "HALF_MAX: usize = 256;"),
    (
        "tools/snc_server.cpp",
        "listen_on(ncfg.host, admin_port, 256)",
        "src/bin/snc_rs_server.rs",
        "set_backlog(&l, 256)",
    ),
    (
        "tools/snc_server.cpp",
        "cfg.runtime.ring_slots = 1024;",
        "src/bin/snc_rs_server/worker.rs",
        "RING: usize = 1024;",
    ),
    (
        "tools/snc_server.cpp",
        "cfg.runtime.overflow_limit = 1024;",
        "src/bin/snc_rs_server/worker.rs",
        "RING: usize = 1024;",
    ),
    (
        "include/snc/native_runtime.h",
        "idle_spin_us = 50;",
        "src/bin/snc_rs_server/worker.rs",
        "IDLE_SPIN: Duration = Duration::from_micros(50);",
    ),
    ("src/core/shard.h", "kCheckpointChunk = 1u << 20;", "src/part.rs", "CHUNK: usize = 1 << 20;"),
    ("src/core/shard.cpp", "kCheckpointSlice = 256;", "src/part.rs", "UNPACED: usize = 256;"),
    ("include/snc/snc.h", "ckpt_wal_high_pct = 200, ckpt_wal_low_pct = 125;", "src/pacer.rs", WAL_PCT),
    ("include/snc/snc.h", "ckpt_backlog_high_pct = 50, ckpt_backlog_low_pct = 25;", "src/pacer.rs", BACKLOG_PCT),
    ("include/snc/snc.h", "ckpt_warn_pct = 80;", "src/pacer.rs", "            warn: 80,"),
    ("include/snc/snc.h", "ckpt_write_window = 4;", "src/part.rs", "window: 4, sync_tokens: 0 }"),
    ("include/snc/types/account.h", "kTypeId = 256;", "src/account.rs", "TYPE_ID: u32 = 256;"),
];

const WAL_PCT: &str = "            wal_high: 200,\n            wal_low: 125,";
const BACKLOG_PCT: &str = "            backlog_high: 50,\n            backlog_low: 25,";

#[test]
fn both_engines_use_the_same_numbers() {
    for (cxx_file, cxx, rust_file, rust) in SAME {
        for (file, text) in [(format!("../{cxx_file}"), cxx), (rust_file.into(), rust)] {
            let source = fs::read_to_string(format!("{}/{file}", env!("CARGO_MANIFEST_DIR"))).unwrap();
            assert_eq!(source.matches(text).count(), 1, "{text:?} in {file}");
        }
    }
}
