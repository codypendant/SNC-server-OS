# Track B CRITERIA.md: proposed values for the open items

**Status: PROPOSED, for Codex review.** These values would fill the open items of `CRITERIA.md`. None of them is set until the freeze commit records them there. No thresholds change. All values are set before any comparative number exists. Garnet is excluded from B1 by cody's decision of 2026-12-02.

**Warm-up and drain.** Each run gets 10 s of warm-up and a drain bound of 10 s after the window, the same for every system. These are the pilot's values (`bench/pilot_plan.json`, `warmup_s`, `drain_s`). A run that does not drain within the bound fails that point.

**Load shape and backlog.** Every system gets 8 client threads at depth 1,024 per thread (`client_threads`, `rate_depth` in the pilot plan). The backlog limit is one number for every system: work owed plus in flight at the end of the window must be at most 8,192 operations, which is depth × threads (plan 4.1). Connections per thread are a per-baseline setting, listed under tuning below. Restate's HTTP/1.1 ingress serves one call at a time per connection, so its connection count sets its concurrency (`docs/handoff/DC1_Harness_Restate_Review.md`, finding 3).

**Cores.** The allocation is PILOT-L, unchanged from the pilot:
- server on physical cores 2, 4, 6, 8, 10, 12, 14, 16 of node 0;
- client on 18, 20, 22, 24, 26, 28, 30, 32;
- housekeeping on 0 and 36;
- every SMT sibling idle.

All of a system's processes are pinned to the 8 server cores, including PostgreSQL's backends and workers, and Restate's server with its SDK process. Plan 4.3 also schedules one sensitivity run with Restate's SDK on spare cores.

**SNC checkpoint for B2 recovery.** This is Profile A's approved checkpoint configuration, unchanged (`bench/pilot_plan.json` profiles.A.checkpoint):
- `checkpoint_s` 60;
- pacing on;
- `ckpt_window` 1;
- `ckpt_io` dsync;
- all other keys as recorded there.

`bench/profile_check.py` already refuses Profile A with any other value.

**Tuning configurations (each list is the most that can be screened; at most 12 per baseline).**
- **PostgreSQL 18 (B1 and outbox):**
  - connections per client thread 2, 4 or 8;
  - `shared_buffers` 8 GB or 32 GB;
  - `commit_delay` 0 or 50 µs with `commit_siblings` 5 (group commit);
  - `wal_buffers` at its default or 64 MB.

  `fsync`, `synchronous_commit` (client sessions) and `full_page_writes` stay on.
- **Outbox delivery:**
  - workers 2, 4 or 8;
  - batch 100 or 1,000;
  - polling every 1 ms, or LISTEN/NOTIFY in place of polling.

  The starting design is `OUTBOX_DESIGN.md`.
- **Restate 1.8.1:**
  - ingress connections per client thread 64, 256 or 1,024;
  - default partition count or 8;
  - RocksDB total memory at its default or 8 GB.

  `rocksdb-disable-wal-fsync` stays forbidden.

**Pinned versions.**
- **SNC:** the freeze commit's SHA.
- **PostgreSQL:** 18 from PGDG. The exact minor version and package hash are captured on the R640 at the identity check.
- **Restate:**
  - server 1.8.1, release tarball sha256 `56f12ccc54ee227657d4d8b070622849977444425184ee242a33e3ccc28bf745` (`bench/restate/build.sh`);
  - Rust SDK 0.13.0 locked in `bench/restate/Cargo.lock`;
  - Rust 1.97.0.
- **Clients:** `resp_bench` and `net_bench` at the freeze SHA.

Binary, config-file and command-line hashes come from the R640 identity check (CRITERIA "R640 identity check"). They are recorded in the run manifest, not in this file.

**Restate's settlement probe read.** The probe calls the Acct object's shared `get` handler through the ingress, the
read Restate offers applications. SQL introspection over the admin API is a debugging interface and is not used. The
choice is made before any R640 number for it exists, and Restate takes the misses if this read is slow (plan 4.1).
- Values: resp_bench counts a probe settled only if the balance read is at least the start plus every probe credit sent
  before it. A non-200 reply, an empty body, `null` or anything but a whole number is an error and a miss.
- Durability: resp_bench logs every probe read's balance in the ack log, and the mark check fails if a balance read
  before the mark is not on the recovered image (`bench/durability/snc.py`, `tests/test_observed_check.py`). This runs
  in the GitHub VM durability jobs for Restate, both PostgreSQL modes and Garnet.
- Under the approved workload: `docs/r640/TB1_RESTATE_PROBE_READ.md` (1M accounts, all transfers, 0.2% probes, SLO 10 ms,
  g = 1 ms, 3,000 probes per point) has not run yet. Its result is reported with the freeze, not used to pick a read.
