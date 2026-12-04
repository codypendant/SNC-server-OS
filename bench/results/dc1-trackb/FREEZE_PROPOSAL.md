# Track B CRITERIA.md: proposed values for the open items

**Status: ACCEPTED (Codex final review, `docs/handoff/TRACK_B_Freeze_Codex_Review_3.md`); the values are recorded in
`CRITERIA.md` by the freeze commit. Revision 3.** Revision 3 answers Codex's second HOLD
(`docs/handoff/TRACK_B_Freeze_Codex_Review_2.md`): effective configuration identity is enforced, and the TB-1 runner
fails closed. Revision 2 answers Codex's HOLD (`docs/handoff/TRACK_B_Freeze_Codex_Review.md`): outbox workers commit synchronously, the Restate probe read is checked for value and durability, the tuning lists are 36 explicit configurations, and versions are pinned and checked. These values would fill the open items of `CRITERIA.md`. None of them is set until the freeze commit records them there. No thresholds change. All values are set before any comparative number exists. Garnet is excluded from B1 by cody's decision of 2026-12-02.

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

**Tuning configurations.** Exactly the 36 configurations in `tuning.json`, 12 per baseline, enumerated before any
screening; no other combination is run, and none is added after a preliminary number. Each one must pass the
dm-log-writes check (20 marks and their negative controls) on the GitHub VMs before it is screened
(`.github/workflows/qualify.yml`, `bench/durability/qualify.py`). Every configuration keeps `fsync`, `synchronous_commit`
(every session, workers included) and `full_page_writes` on: `pg.py` accepts only the settings `tuning.json` uses, resp_bench
refuses a PostgreSQL session where any of the three is not on, and `restate.py` refuses any `RESTATE_*DISABLE_WAL*`
variable. Every PostgreSQL configuration sets `max_connections` 300, since 8 threads × 8 connections × 2 is 128, above the
default of 100. Qualification runs the frozen 8 client threads. Grounds for the cuts:
- **PostgreSQL B1 (PG-01..12):** connections per client thread 2, 4 or 8; `commit_delay` 0 or 50 µs with
  `commit_siblings` 5; `wal_buffers` default or 64 MB. `shared_buffers` is 8 GB in all 12: the 1M 200-byte accounts and
  their index are well under 1 GB, so 32 GB cannot change what is cached, and a 32 GB setting cannot be qualified on a
  16 GB GitHub VM. This removes the 12 of the 24 combinations Codex counted.
- **PostgreSQL outbox, B2 (OB-01..12):** workers 2, 4 or 8; batch 100 or 1,000; `commit_delay` 0 or 50 µs with
  `commit_siblings` 5. Fixed: 4 connections per client thread (the middle of B1's range), `shared_buffers` 8 GB and
  `wal_buffers` at PostgreSQL's default (B1's base values), polling with a 1 ms idle sleep, so all 12 go to the outbox's
  own settings. LISTEN/NOTIFY is dropped: it is not implemented, and a 1 ms poll is a tenth of the 10 ms SLO.
- **Restate 1.8.1, B2 (RS-01..12):** ingress connections per client thread 64, 256 or 1,024; partitions 24 (Restate's
  default) or 8; RocksDB total memory 2 GiB (the default `restate-server --dump-config` reports) or 8 GiB. The values
  are set explicitly, so a default that depends on the host cannot differ between the VM and the R640.

**Pinned versions** (`pins.json`, checked by `bench/identity.py`, which exits 1 on any difference).
- **SNC:** the freeze commit's SHA.
- **PostgreSQL:** PGDG packages `postgresql-18` and `postgresql-client-18` at `18.7-1.pgdg24.04+5` (PostgreSQL 18.7) for
  Ubuntu 24.04, the release on both the GitHub VMs and the R640, with the client library `libpq5`/`libpq-dev`
  at PGDG's `19.0-2.pgdg24.04+1`. The workflows install exactly these versions.
- **Restate:** server 1.8.1 from the release tarball checked by sha256 in `bench/restate/build.sh`; the server binary's
  sha256 is pinned too. Rust SDK 0.13.0 locked in `bench/restate/Cargo.lock`. Rust 1.97.0 in `rust-toolchain.toml`.
- **Clients:** `resp_bench` and `net_bench` at the freeze SHA.

**Effective configuration.** Every qualification run first runs `bench/identity.py ... --config ID` under the exact
environment the run gets. For Restate it reads `restate-server --dump-config` and requires the entry's partition count
and RocksDB memory and every `rocksdb-disable-wal*` false; for PostgreSQL it requires `$PG_SETTINGS` to equal the entry,
and `pg.py` then checks each setting with `SHOW` on the running server. A wrong or unreadable value fails the
qualification before any mark. The run's last line records the configuration's effective values and the identity
output's hash next to the durability result, and `qualify.yml` uploads it as the `qualification-ID` artifact. The TB-1 runner applies the same check for RS-01 on the R640.
`tests/test_identity.py` shows that a default left in place, a wrong value, an unknown ID and WAL fsync off all fail.

**Identity on the VMs and the R640.** `bench/identity.py postgres PGBIN` or `restate RESTATE_DIR` prints one JSON object:
the pinned package versions and upstream binary hashes, which must match, and the hashes of the locally built binaries,
the compiler, the harness files and `tuning.json`, which are recorded. Every qualification job and every R640 card runs it
first. `identity.py compare A B` compares two outputs key by key and exits 1 if any field differs or is missing on
either side, other than the ones that are per host: the checked-out `commit` (the PR merge commit on the VMs, main on the R640)
and the locally built `c++`, `resp_bench sha256` and `snc-restate sha256`. The harness files, including `identity.py`,
`dlw.py` and `snc.py`, are compared by hash instead of by commit.

**Restate's settlement probe read.** The probe calls the Acct object's shared `get` handler through the ingress, the
read Restate offers applications. SQL introspection over the admin API is a debugging interface and is not used. The
choice is made before any R640 number for it exists, and Restate takes the misses if this read is slow (plan 4.1).
- Values: resp_bench counts a probe settled only if the balance read is at least the start plus every probe credit sent
  before it. A non-200 reply, an empty body, `null` or anything but a whole number is an error and a miss.
- Durability: resp_bench logs every probe read's balance in the ack log. The mark check reads the recovered image
  before anything can deliver again (Restate without its service, PostgreSQL before the outbox workers start) and
  fails if a balance a read returned before the mark is missing (`snc.seen_bad`, `tests/test_observed_check.py`). The
  GitHub VM jobs run it for Restate, both PostgreSQL modes and Garnet, and report how many marks it bound. It is not run
  on the R640. The mechanism it guards against is shown directly for PostgreSQL by `tests/test_pg_outbox_sync.py`; for
  Restate it rests on these checks and on Restate applying state only from its durable log (INF), with no separate
  negative control.
- Under the approved workload: `docs/r640/TB1_RESTATE_PROBE_READ.md` (1M accounts, all transfers, 0.2% probes, SLO 10 ms,
  g = 1 ms, 3,000 probes per point) has not run yet. Its result is reported with the freeze, not used to pick a read.
