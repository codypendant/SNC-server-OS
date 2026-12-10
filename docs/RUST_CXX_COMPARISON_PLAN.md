# SNC Rust/C++ architectural comparison plan (PROPOSED revision 2, authorizes nothing)

## 0. Status, authority and labels

- **Source.** cody's directive "SNC — Next Research Phase: Independent Rust Implementation and Architectural
  Comparison", 2026-12-10 05:22 UTC, filed verbatim in `docs/handoff/SNC_Rust_CXX_Research_Direction_20261210.txt`.
  This document answers its section 9, items 1 to 8, in sections 2 to 9 below.
- **What this is.** A bounded plan for review by Codex and cody. Not a result, not a decision, not a contract.
- **What it authorizes.** Nothing. No code, harness, run, Rust slice, contract change, change to B1, Track B
  `CRITERIA.md` or the C++ engine. Every stage and increment below is **PROPOSED** unless section 1 names an existing
  authorization that covers it.
- **Separation.** This campaign is not B1, B2, Track A, the demand check or the agent-runtime work. Its results are
  never mixed with theirs and never restate the B2 outcome (directive sections 5 and 7).
- **Revision 2** applies the coordinator's design review of revision 1 (`4a7f4e2`), each point checked against the
  code: (1) U-7 sequence across the two engines made explicit (section 9 OD-2, OD-7; register X-3; W4); (2) X-11
  reclassified from the C++ flush mechanism (FACT below); (3) the CPU-bound diagnostic uses tmpfs for both engines,
  no switch added to Rust (5.4 rule 10, A-1); (4) CRC named in the register (X-13) and the decisions (OD-9). On (4)
  the review's premise was wrong and revision 1 was too: **C++ also uses a byte-at-a-time table CRC-32C**
  (`src/core/wal_format.cpp:22-27`), not the hardware instruction, so CRC is not a difference between the engines.
  Also a rule added to 5.2: in-process tables are diagnostic; the counted comparison is the same-client network table
  plus recovery.
- **Baseline.** `main` at `3251ea9` (PR 254 merged). PR 255 (Rust slice 2c benchmark) is open; its numbers are
  exploratory, never counted results.
- **Labels** (`docs/ENGINEERING_PRINCIPLES.md`): **FACT** = read in this repository (file:line or test cited);
  **INF** = our inference from facts; **UNRESOLVED** = not known, with what would settle it.

### Recommendation in one paragraph

Approve the plan; decide U-7 before anything counted includes refusals; let Stage A's measurement work and the three
Stage B increments proceed one reviewed slice at a time; run Stage A and Stage B counted cells together in one R640
campaign after Stage B, so cody's R640 time is spent once on engines whose commit architecture is comparable; keep
D-02 as research in parallel and label every result "pre-D-02". Stage C stays an outline until Stage B reports.

## 1. Existing authorizations (precise)

| Authorization | What it covers | What it does not |
|---|---|---|
| SNC-ADR-RUST-001, accepted 2026-11-15 (`docs/adr/SNC-ADR-RUST-001.md`) | direction: Rust-native production engine, C++ the behavioral reference, spec authoritative, differential testing | any implementation by itself (its Timing clause) |
| cody "Go.", 2026-12-10 00:51 UTC (`docs/handoff/RUST_Slice1_Owner_Decision.md`) | Rust slice 1 (one shard, execute, WAL, recovery, differential and crash tests), **and** resuming B1 | later slices, contracts, R640 runs, dependencies |
| cody "Yeah, continue with the Rust.", 2026-12-10 04:13 UTC (AGENTS.md log, slice 2 entry) | slice 2: run loop and server (2a), dm-log-writes and C7 fault tests (2b, PR 254 merged), benchmark (2c, PR 255 open) | anything after PR 255 |
| This directive, 2026-12-10 05:22 UTC | this plan, as a document for review | "Do not begin additional implementation slices merely because they appear in this proposed roadmap" |

Everything in sections 4 to 8 beyond PR 255 is PROPOSED and needs its own owner yes (section 9).

## 2. Capability and guarantee matrix (item 1)

Cell values: **impl** (implemented, with evidence), **impl (code)** (by code reading, no test pins it), **partial**,
**absent**, **defect** (known violation of the spec or contract). Clause IDs: `C1`-`C13` from the v0.1 spec's
crash-consistency rules (`docs/spec/SNC_v0.1_Object_Execution_Specification.md` section 12), `AFR-G-nn` from
`docs/SNC_GUARANTEES.md` (PROPOSED except where it says ACCEPTED). All cells FACT unless marked.

| Row | C++ (`src/`, `include/`) | Rust (`rust/`) | Evidence |
|---|---|---|---|
| ObjectID shape, minting from a lease | impl | impl | `rust/src/id.rs:5-18`; differential test (`rust/tests/differential.rs`) |
| C12 mint lease durable before serving | impl (code) | impl | C++ `engine.cpp:1066-1072`; Rust `rust/README.md` "Design", `tests/shard.rs` leases |
| AFR-G-02 lease never reissued after superblock rollback | **defect** (R-23 UNRESOLVED) | **defect**, same exposure (U-5) | `SNC_GUARANTEES.md` AFR-G-02, AFR-R-23; `rust/README.md` U-5 |
| C13 no init over existing data | impl (code) | impl; a crash mid-init leaves an unopenable dir (U-8) | C++ `engine.cpp:958`; `rust/README.md` U-8 |
| execute: two-phase validate/apply, version check (AFR-G-57) | impl | impl; validate and read-apply get `&[u8]` (no mutation by type) | `shard.cpp:609-621`; `rust/src/shard.rs:297-340`; differential test |
| Refusal statuses vs C++ | reference | match except D-1 (types 1, 2) | `rust/README.md` D-1..D-3 |
| C1 ack after durability, mutations | impl | impl; enforced by the `Pending`→`Reply` type | `shard.cpp:461-470`; `rust/src/shard.rs:211-260` |
| C1 default reads wait for the object's LSN | impl | impl | `shard.cpp:627`; `rust/src/shard.rs:322` |
| State-dependent refusals wait for durability (U-7) | **absent**: answered at once | **absent**: answered at once (matched) | `shard.cpp:609-621` (no `wait_lsn`); `rust/README.md` U-7. Spec silent (section 3) |
| Deleted object reports gone only once durable | impl | impl | `shard.cpp:575-576`; `rust/src/shard.rs:260` |
| Sessions, dedup of sequenced requests (AFR-G-21) | partial (AFR-G-22 VIOLATED per spec) | **absent**: sequenced requests refused (D-6) | `SNC_GUARANTEES.md` G-21, G-22; `rust/README.md` D-6 |
| WAL format v1 bytes | impl | impl; reads the C++ WAL | `docs/WAL_FORMAT_V1.md`; differential test |
| C2 durability is a prefix | impl (one flush in flight) | impl (synchronous flush) | `storage.h:200-201`; `rust/src/wal.rs:317` |
| C4 valid record after an invalid one = corruption | partial: a gap between segments is fatal; damage inside the newest segment ends the scan silently | impl within a 2 MiB flush cap; damage inside the last 2 MiB of the newest segment still reads as a torn tail (U-1) | `storage.cpp:383-410`; `rust/src/wal.rs:20,212`; `tests/recovery.rs` |
| AFR-G-14(a) fail closed on detected damage | **defect** (AFR-R-01, ruled DEFECT) | impl outside the last flush window; U-1 inside | `SNC_GUARANTEES.md` AFR-G-14, AFR-R-01 |
| AFR-G-14(b) end-of-log boundary (D-02) | **absent** | **absent** | `SNC_GUARANTEES.md` AFR-D-02 (owner HOLD) |
| Recovered bytes synced before they count | absent (INF from reading `scan_stream`; no sync at open found) | impl | `storage.cpp:362-440`; `rust/README.md` "Design" |
| C7 write or sync error stops the process | impl (code): `storage_fatal` on every path | impl; real faults tested for flush write (EIO→EROFS, ENOSPC) and rollover create; other paths untested (U-6) | `storage.cpp:65,70,818`; `rust/durability/c7.py`; no C++ real-fault test found (grep of `tests/`, `bench/durability/` for ENOSPC/EROFS/dm error) |
| Read error during recovery is a named refusal (FM-5) | **defect**: `read_file` is fatal, so a restart loops | impl (code): `open` returns `OpenError::Corrupt` naming the file; no fault test | `AFR_001_DURABILITY_CONTRACT.md` 4.1; `rust/src/wal.rs:183` |
| `O_DIRECT` required for guarantees | **defect**: buffered fallback accepted, reported only in STATS/gauges (`wal_direct`) | falls back, reported by `Shard::direct_io()`; not refused | `AFR_001_DURABILITY_DECISIONS.md` (direct I/O); AGENTS.md S0 entry; `rust/README.md` A-3 |
| Power loss, VM loop device (dm-log-writes) | impl: 20/20 (#190) | impl: 20/20, negative control 20/20, missing-sync mutation fails 20/20 (PR 254) | `docs/handoff/DC1_Harness_Slice3_Review.md`; `rust/README.md` "Tests" |
| Power loss, real device cache/PLP | UNRESOLVED (R640 PLP unverified, TB-0) | UNRESOLVED (U-2) | `bench/results/dc1-trackb/TB0_RESULT.md` |
| Directory lock, one process per data dir | impl | impl (`flock`) | `rust/README.md` "Design" |
| Recovery: replay idempotent in LSN order (C11) | impl | impl | `tests/recovery.rs` |
| Checkpoints, WAL deletion (C5, C6, C10) | impl; checkpoint `max_lsn` too low for D-06 (recorded) | **absent**: segments never deleted (U-4) | `AFR_001_D06_BOUNDARY.md` item 7; `rust/README.md` U-4 |
| Group commit | impl: flush at 64 KiB or 50 µs, io_uring `RWF_DSYNC`, execution continues during a flush | partial: one synchronous `pwrite`+`fdatasync` per batch on the shard thread | `storage.h:139-140`; `storage.cpp:643-650`; `runtime.cpp:213-225`; `rust/README.md` "Server" |
| Segment preparation | spare segment allocated and synced off the shard thread | sparse file created at open/rollover on the shard thread | `storage.h:150-160`; PR 255 results README |
| Pinned run loop | impl (pinned workers, native runtime) | **absent** (D-8 context) | `docs/CPU_PLACEMENT_R1.md`; `snc_rs_server.rs` |
| Network replies | nonblocking: one `ConnSet` per shard, polled from the shard loop, output queued to 8 MiB | blocking writes from the shard thread (D-8); `APPLIED` replies wait for their batch (D-7) | `src/net/server.cpp:1-4`; `conn_set.cpp:9`; `rust/README.md` D-7, D-8 |
| Multi-shard, slot map (XXH3, 4096 slots), routing | impl | **absent** | `slot_map.h`; `object_id.cpp:15`; D-5 |
| Cross-shard dispatch over SPSC rings | impl | **absent** | `src/native/ring.h` |
| Secondary index (shard-local, cross-shard gather) | impl | **absent** (INDEX refused, D-6) | `shard.cpp:1271-1416`; `docs/ROUTING.md` |
| Transfers, durable follow-ups, settlement | impl (D.1, D.2 complete) | **absent** | `docs/TRANSFERS.md`; `docs/FOLLOWUP_INTAKE_DESIGN.md` |
| Shard-count remap at boot (C9) | impl; remap write order a recorded nonconformance | **absent** | `AFR_001_DURABILITY_CONTRACT.md` step 9a |
| Replication, HA, fencing, migration | impl with recorded gaps (`SNC_GUARANTEES.md` section 13) | **absent**; out of scope for this campaign | `docs/REPLICATION.md` |

Reading the matrix (INF): Stage A rows are all present in both engines except checkpoints, sessions and the commit
architecture. Stage C rows are all absent in Rust. Two rows favour Rust structurally (C4 window, sync at open); none
of the C++-only rows is a defect Rust should copy.

## 3. Discrepancy register

Classes are cody's five. Each entry also gets the harness treatment of `SNC_GUARANTEES.md` section 15 (`EQ`, `ND`,
`KD`, `DUR`, excluded). Known C++ defects are never copied into Rust for parity (directive section 1).

| ID | Discrepancy | Class | Harness treatment | Next step |
|---|---|---|---|---|
| X-1 | Rust refuses mid-log WAL damage (C4) that C++ ends silently at in the newest segment | **C++ defect** (AFR-R-01 DEFECT) | `KD` for C++, required for Rust | none in Rust; C++ fix only under its own authorization, after B1 (section 9, OD-7) |
| X-2 | Damage in the last 2 MiB of the newest segment reads as a torn tail (Rust U-1; C++ for any size) | **specification gap** (D-02 unselected) | excluded from equivalence; listed every run | D-02 research item (section 4) |
| X-3 | State-dependent refusals answered from undurable state (U-7), both engines | **specification gap**; after OD-2, a **C++ defect** until C++ implements the ruling | excluded from counted runs until both engines implement the ruled behaviour | OD-2, then the sequence in OD-7 |
| X-4 | C++ waits up to 50 µs for its group-commit timer at depth 1; Rust commits per batch | **accepted behavioral difference** (policy, not correctness) | `PERF` only; the timer value is stated with every result | Stage A runs both C++ settings (50 and 0) |
| X-5 | C++ `links_generation` store retried at run time | **C++ defect** (recorded, B7) | `KD`; not in Stage A/B scope | none now |
| X-6 | C++ recovery read `EIO` loops instead of a named refusal; Rust refuses by name (code only) | **C++ defect** (recorded, FM-5) | `KD` | Rust's refusal put under a real read fault in increment R-0 |
| X-7 | C++ checkpoint `max_lsn` too low for D-06 truncation | **C++ defect** against a PROPOSED direction | `KD`; Rust has no checkpoints yet | carried into Stage C checkpoint design |
| X-8 | C++ remap writes before its checkpoint record (step 9a) | **C++ defect** (recorded nonconformance) | `KD`; Rust has no remap | Stage C design input |
| X-9 | Both engines run on a buffered WAL when `O_DIRECT` is refused, reporting it but not refusing | **specification gap**: the contract puts a buffered WAL outside every guarantee, and a runtime refusal is only PROPOSED (`AFR_001_DURABILITY_DECISIONS.md`) | runs with a buffered WAL are void | gate in every run (section 5.4) |
| X-10 | C++ client types 1, 2 (sessions, slot state) answer `E_BAD_ARGS`, Rust `E_TYPE_MISMATCH` (D-1) | **accepted behavioral difference** until Rust has those types | `ND` | revisit in Stage C |
| X-11 | Rust syncs recovered segments at open; C++ does not | **accepted behavioral difference**, explained by the flush mechanism. FACT: every C++ WAL write carries `RWF_DSYNC` when `wal_sync` is on, on both the io_uring path and the synchronous `pwritev2` fallback (`runtime.cpp:211-233`, `storage.cpp:687`), and a new segment's header is written and `fsync`ed before use (`storage.cpp:560-565`); so a completed C++ write is already durable and there is no written-but-unsynced window to close. Rust writes and then calls `sync_data()` (`wal.rs:330`), so a process killed between the two leaves such a window; the sync at open closes it. INF: C++ has the window only after a write that failed or completed partly, which aborts (C7); a restart without a reboot can then read bytes that are on no stable medium (the FM-12 note in `AFR_001_DURABILITY_CONTRACT.md` names this for the buffered fallback). Those bytes were never acknowledged | `ND` for recovery time; reported | none; the C7 failed-write case is in R-0 |
| X-12 | Rust recovery 1.2-1.4x slower on VMs (PR 255) | **unresolved** (not profiled; suspects in PR 255 README; the table CRC is not a difference, X-13) | exploratory only | profile in Stage A before any claim |
| X-13 | CRC-32C implementation | **no discrepancy**: both engines use the same byte-at-a-time 256-entry table (`wal_format.cpp:22-27`, `rust/src/crc32c.rs`). Rust's crate forbids `unsafe` and dependencies, so a hardware CRC would be a policy change, not a language limit | `EQ` (same bytes) | OD-9 |

## 4. Correctness gaps that affect comparison validity, in priority order (item 2)

1. **U-7, state-dependent refusals.** A refusal's latency means "answered from memory" today. If the contract makes
   it wait for the object's `last_lsn`, a refusal costs a commit wait, so any counted cell with refusals would change
   meaning. FACT: the v0.1 spec's C1 covers mutations and reads, not refusals; `AFR-G-08` says a refusal means "not
   applied" and is silent on durability; both engines answer at once (`shard.cpp:609-621`, `rust/src/shard.rs:312`).
   **Recommendation (INF):** a refusal that reports object state (`E_VERSION_CONFLICT` with the current version,
   `validate` refusals such as `E_APP`) is a read and waits like one, unless `allow_undurable`. This matches how C++
   already treats `E_NOT_FOUND` on a deleted object (`shard.cpp:575-576`) and does not touch R2′ or R9 (local
   acknowledgement only). Needs cody's yes after Codex's review; then a crash test in both engines (balance 100,
   `withdraw 100` undurable, `withdraw 50` refused, crash: the refusal must not have been sent). Until ruled, refusal
   cells are excluded from counted runs.
2. **D-02 / U-1, end-of-log boundary.** Neither engine meets AFR-G-14(b). Both lack it equally, so a pre-D-02
   comparison is fair, but a watermark (option (a)) adds a synced write to the acknowledgement path, so every result
   is labelled **pre-D-02** and may not predict a post-D-02 engine. Prior-art corpus already in the repository:
   `docs/AFR_001_STORAGE_COMPARISON.md` (PG `minRecoveryPoint`, RocksDB, raft-engine, CTRL), `AFR_001_DURABILITY_CONTRACT.md`
   section 8 (PAR, etcd), the `AFR_001_D02_*` notes and X-2 preregistration (`docs/X2_PREREG.md`). **Proposed item
   (research only):** a short gap note on what the corpus does not yet answer for a single-node watermark; no
   selection (owner HOLD of 2026-11-16 stands).
3. **R-23 / U-5, lease and superblock rollback.** Does not change performance; it changes whether "identity never
   reused" can be claimed. Both engines share it. Comparison cells are unaffected; claims about identity are
   UNRESOLVED in both until R-23 is ruled.
4. **C7 paths not yet faulted (U-6).** A sync failing after its write, later steps of segment creation, the sync at
   open. Required before a counted run claims "C7 equivalent". **Proposed increment R-0**: extend `c7.py` to those
   paths and to a recovery read error (X-6); same CI job, no engine change unless a defect is found.
5. **D-8 and D-7, blocking replies.** Network cells are not comparable until fixed (Stage B increment B-3).
   In-process cells are unaffected.
6. **U-2, real device cache and power-loss protection.** dm-log-writes on a VM loop device shows the sync is issued;
   it does not show the R640 SSD keeps it. Both engines share the device, so relative results stand; absolute
   durability claims on the R640 stay UNRESOLVED.

## 5. Staged methodology and comparability (items 3 and 4)

### 5.1 Minimum Rust increments for a meaningful first benchmark (item 3)

Stage A needs **no engine change** beyond what is merged, only measurement (increment A-1) and R-0. Stage B needs
three increments, each its own slice, review and owner yes:

| Increment | Scope | Why it is needed | Recommended form (INF) |
|---|---|---|---|
| R-0 | C7 coverage of the remaining paths; recovery read error | "C7 equivalent" is a precondition of every counted cell | test-only unless a defect appears |
| A-1 | measurement: create/delete and refusal mixes, p95/p99.9, CPU, memory, WAL bytes and commit counters, tmpfs diagnostic runs (5.4 rule 10) | the directive's Stage A metrics; PR 255 has none of these | extend PR 255's `shard_bench`/`bench.py` and add counters; no engine logic change and no benchmark-only switch in engine code |
| B-1 | pinned run loop: shard on one CPU, bounded queue from connection threads, configurable commit trigger (bytes or µs, 0 = per loop) | C++ is pinned with a timed commit; without it, every network number mixes scheduling with the engine | std only, no `unsafe` |
| B-2 | pipelined group commit: one flush in flight (C2), execution continues | the main architectural difference at depth > 1 (C++ io_uring) | a sync thread with `std::fs` first; io_uring only if measured necessary and separately authorized (it needs a dependency or `unsafe`, ADR rule) |
| B-3 | nonblocking reply path; `APPLIED` replies leave when applied (D-7, D-8) | makes network cells comparable | std only |

After each B increment the full correctness gate (5.4) reruns on the new commit before any number from it is used.

### 5.2 Stages

**Stage A, single shard (directive section 3).** Compare the two engines with their own in-process drivers (Rust
`shard_bench`, C++ `snc_bench --shards 1 --no-checkpoint`) and, as a separate table, over TCP with one client
(`net_bench`) only after B-3. Rows: create/delete, read, mutation, version check and refusal (after OD-2), WAL bytes,
commit latency, recovery time, memory, CPU. Each cell is run in two commit modes, reported separately:
**single** (depth 1; C++ at `--group-commit-us 0` and at its default 50, both stated) and **group** (depth 32 and
256). Recovery is compared without checkpoints (Rust has none), after a fixed WAL volume.
**Rule:** the in-process tables are diagnostic per driver. The counted comparison is the same-client network table
after B-3, plus recovery.

**Stage B, equivalent execution architecture.** The Stage A cells again after B-1..B-3, plus the network table. The
equivalence table below is part of the criteria; any row that stays different is named with its expected effect.

| Dimension | C++ | Rust after B | Expected effect if different (INF) |
|---|---|---|---|
| CPU affinity, NUMA | pinned worker, node 0 | pinned, same CPU | none if matched |
| Flush mechanism | io_uring write with `RWF_DSYNC` | `pwrite` + `fdatasync` on a sync thread | one extra syscall per flush; diagnostic: C++'s synchronous `pwritev2` fallback path (`runtime.cpp:68-69`) |
| Commit trigger | 64 KiB or 50 µs | configurable, set to the same values | none if matched |
| Segment preparation | fallocated spare, off thread | sparse, at open/rollover | PR 255: within about 10% at 4 KiB on VMs; measured, not adopted |
| Object table | open-addressed `LocalMap` (`local_map.h:1`), XXH3 | `HashMap` with SipHash | implementation effect; ablation by swapping the hasher in a diagnostic build |
| CRC-32C | byte-at-a-time table (`wal_format.cpp:22-27`) | the same table | none: same algorithm (X-13) |
| Network | per-shard epoll set, nonblocking | per-connection threads, nonblocking replies | thread hand-off cost; stated, not hidden |
| Build | `-O2`/`RelWithDebInfo` as in CMake | `--release` | compiler flags, target CPU level and LTO recorded; same target CPU level for both |

**Stage C, multi-shard (outline only).** Features in the directive's order: per-core ownership and the slot map,
routing, cross-shard execution over SPSC rings, secondary index, durable follow-ups and transfers, cross-shard
settlement, multi-shard recovery (with checkpoints and C9 remap, because Profile A recovery uses checkpoints). Ends
with a B2-comparable workload: `--transfer 100 --xfer-local 0`, 1M entities, full settlement, same probe rules as
Track B but its **own** criteria file, never B2's verdict. No design here; each feature is a slice proposal with its
own prior-art pass.

### 5.3 Attribution: language, implementation, architecture

Every reported difference names one of:
- **architecture effect**: different structure (threading, commit pipeline, reply path). Stage B removes most of these.
- **implementation effect**: a component choice inside the same structure (hash, buffer reuse). Claimed only
  after a profile and an ablation build that swaps the one component.
- **language effect**: what remains with architecture and implementation matched. Claimed only with an ablation that
  isolates it; otherwise reported as "not separated".

A difference with no ablation is reported as UNRESOLVED attribution, not as a language result. A Rust property that
prevents a class of defect by type (the `Pending`→`Reply` acknowledgement, borrow-checked `validate`) is reported as
an architectural finding in its own section, with the test or mutation that shows it.

### 5.4 Comparability criteria (all must hold for a cell to count)

1. **Same guarantees.** Both engines' matrix rows used by the cell are impl or partial-with-the-same-gap; both run
   with `O_DIRECT` confirmed at runtime (buffered = void); sync on; same durability class.
2. **Correctness gates on the exact measured commits:** differential test (60 seeds), dm-log-writes 20/20 marks with
   the negative control rejecting (hosted VM), crash rounds, C7 job, and for the measured C++ commit its existing
   ctest and dm-log-writes job. A gate failing on either engine voids that engine's cells.
3. **Same host, cores, NUMA node, device, filesystem and mount options**, captured in a manifest
   (`bench/manifest.sh`, `bench/identity.py` pattern): commits, compiler versions, flags, binary hashes, runtime
   settings, governor, `numa_balancing`, device cache and FUA state.
4. **Same workload:** population, seed, mix, depth, warm-up and window; open-loop rate cells use `net_bench --rate`.
5. **Repetition:** at least 5 reps per cell, engines alternating first/second, fresh data directory; report median,
   min-max and coefficient of variation; a cell with CV above a preregistered limit is rerun once, then reported
   as noisy.
6. **Percentiles only where samples support them:** p99 needs at least 10,000 samples in the run and p99.9 at least
   100,000 (100 tail samples), else "insufficient samples".
7. **Difference rule** (PROPOSED numbers, frozen before counted runs): engines differ only if the median ratio is
   outside [0.95, 1.05] **and** the min-max ranges do not overlap; otherwise "no measurable difference".
8. **Investigate before reporting:** any ratio outside [0.67, 1.5], or a result that contradicts the matrix, is
   profiled and explained (or marked UNRESOLVED) before it appears in a result.
9. **Weaker guarantees void the result**, whatever its speed (directive section 6).
10. **Sync-bound and CPU-bound are separated:** each cell also has a diagnostic run with both engines' data
    directories on tmpfs, the same condition for both, where a sync costs almost nothing. Whether tmpfs accepts
    `O_DIRECT` depends on the kernel (FACT: this container's 6.18 kernel accepts it; `rust/README.md` A-3 saw a
    refusal), and both engines fall back to buffered writes the same way when it is refused (C++
    `storage.cpp:543-549`, Rust `wal.rs:352`), so each run records both engines' actual direct-I/O state (C++
    `wal_direct` gauge, Rust `Shard::direct_io()`) and the two must match. These runs are void for
    durability, labelled diagnostic, and never compared as durable results. C++'s `--no-sync` (`snc_bench.cpp:282`,
    `wal_sync` off) is not used, because Rust has no equivalent and none is added. A durable cell whose throughput is
    within 10% of its device's measured commit rate is "sync-bound" and says little about either engine's code.

## 6. Hardware, workloads, instrumentation, evidence (item 5)

**Hosted VMs (now, no R640):** correctness gates (CI), harness shake-out, exploratory numbers. GitHub VMs show
`fdatasync` stalls above about 32 ms (found while fixing `test_net_bench_verify`, PR 223), so their numbers are never
counted.

**R640 (counted runs, cody's hands):** allocation PILOT-L node 0 (`docs/R640_TOPOLOGY.md`), data on
`/srv/snc-data` found by `findmnt`, `bench/root_prep.sh` host state, card rules of `docs/r640/README.md` (heat,
one paste, results to an `r640-rc-*` branch, safe to stop between cells). Estimated counted time, Stage A+B
together: about 4 h in two sessions (INF: 4 workloads x 3 depths x 2 engines x 5 reps at 45 s is about 90 min;
recovery 3 sizes x 2 x 5 about 30 min; network table after B-3 about 70 min; plus identity and preflight).

**Workloads (single shard, Account type, 1M objects, 200-byte payloads; PROPOSED):**
- W1 mutations: 100% deposits.
- W2 mixed: 50% reads, 50% deposits.
- W3 churn: 50% creates, 50% deletes at a steady population (needs A-1).
- W4 refusals: 90% deposits, 10% version-conflict or insufficient-funds refusals. Counted only once both engines
  implement the behaviour OD-2 rules; until then excluded, never compared across different contracts.
- R recovery: reopen after 1, 4 and 16 segments of W1, no checkpoint.
Depths 1, 32 and 256; closed loop for capacity, one open-loop rate at 70% of the lower engine's capacity for
latency.

**Instrumentation per run:** ops/s; p50/p95/p99/p99.9 (5.4 rule 6); CPU from `getrusage` of the server (user and
system µs per op) and per-thread `pidstat`; peak and settled RSS (`VmHWM`, `VmRSS`) and bytes per object; WAL bytes
written per op (WAL directory size delta and `/proc/<pid>/io`), commits per second, records per commit, flush latency
histogram (C++ already exports it; Rust needs counters, A-1); a 10 s `blktrace` sample showing flush or FUA; recovery
wall time and records replayed per second.

**Evidence:** a criteria file of its own, proposed `bench/results/rust-cxx/CRITERIA.md`, frozen with its sha256 in a
`docs/handoff/` freeze record before counted runs (the Track B pattern); raw CSVs, manifests and gate logs per run
under `bench/results/rust-cxx/`; R640 raw files stay on the host with sha256 manifests in the branch.

## 7. Ownership across lanes (item 6)

| Lane | Who | Does |
|---|---|---|
| Owner | cody | decides each gate in section 9; runs R640 cards |
| Research coordination | coordinator (Fable) | plans, reviews designs and results, keeps this plan and the register current |
| Implementation | a Rust implementation thread (Claude, Opus) | one slice per PR: R-0, A-1, B-1, B-2, B-3; no scope beyond its slice |
| Independent verification | three separate reviewers per code change (Claude subagents told to break it: source review, test/mutation review, durability/QA review) | findings fixed or recorded before the PR returns |
| External review | Codex (relayed by cody) | reviews this plan, the criteria freeze, each slice and each result |
| C++ reference | unchanged during B1; fixes only under their own authorization | X-1, X-5..X-9 recorded, not fixed here |

## 8. Effort and stopping conditions (item 7)

Effort basis (INF): slices 1 and 2 each took about one implementation session from go to PR; review rounds through
cody and Codex took the rest. Ranges below are implementation sessions plus review rounds, and assume one review round
takes about a day.

| Stage / item | Effort | Stop and document when |
|---|---|---|
| Plan review (this PR) | 1-2 review rounds | cody approves, or asks for a narrower plan |
| R-0 C7 coverage | 1 session, 1 round | all paths fault and abort correctly (done), or a Rust defect is found (fix in the same slice, recorded) |
| A-1 measurement | 1-2 sessions, 1-2 rounds | metrics present in both engines on VMs; or a metric cannot be measured equally (document, drop it from the criteria) |
| Stage A exploratory (VM) | 0.5 session | results explained per 5.4 rule 8, or an UNRESOLVED list is written |
| B-1, B-2, B-3 | 1-2, 2-4, 1-2 sessions; 1-2 rounds each | each passes the full gate and its VM comparison against the previous Rust commit; stop the stage if an increment cannot keep the gate green after two attempts, and report why |
| Criteria freeze | 1-2 rounds | Codex approves and cody says go |
| R640 counted A+B | 2 sessions of about 2 h (cody) | all cells valid, or the invalid-run rule hits twice in a cell (cell UNRESOLVED) |
| Stage C | 4-10 weeks with reviews (wide range: transfers and multi-shard recovery are the bulk) | outline only now; reconsider after Stage B reports |

Stage-level stop rules (negative results count):
- **Stage A** stops with a report if, after the gates pass, every group-commit cell is sync-bound on the R640: then the
  single-shard engine code is not what limits SNC on this device, and that is the finding.
- **Stage B** stops if B-2 cannot keep C2 and the dm-log-writes gate green; the report then says pipelining was not
  achieved in Rust with std only, and why.
- **Stage C** does not start without a new owner decision after the Stage B report.

## 9. Decisions for cody (item 8), each with one recommendation

| # | Decision | Recommendation | Why |
|---|---|---|---|
| OD-1 | Approve this plan as the campaign's direction (numbers stay PROPOSED until the criteria freeze) | **Yes** | it is bounded, separate from B1, and starts nothing by itself |
| OD-2 | U-7 contract direction | **State-dependent refusals wait for the object's last LSN unless `allow_undurable`**; Codex reviews the text first. Sequence: Rust implements it in its own authorized slice with the crash test; C++ follows only after B1 closes (OD-7), and stays a known difference (X-3) until then | a refusal that reports state is a read; C++ already does this for a deleted object |
| OD-3 | Authorize R-0 and A-1 (test and measurement only, no engine logic) | **Yes**, as two slices | they are preconditions of any fair counted cell |
| OD-4 | Do Stage A counted runs wait for Stage B? | **Yes**: one R640 campaign after B-3 covering A and B cells; VM-only exploratory Stage A before | saves R640 time and room heat; network cells are not comparable before B-3 anyway |
| OD-5 | Authorize Stage B increments | **One at a time**: B-1 now, B-2 and B-3 each after the previous one's review | the directive asks for separately reviewed increments |
| OD-6 | Order of D-02 vs Stage B | **Stage B first**, D-02 as a research note in parallel; all results labelled pre-D-02 | D-02 is on owner HOLD with deep dependencies (R-23, O-FLOOR); both engines lack it equally |
| OD-7 | C++ reference commit and C++ fixes during this campaign | **Measure C++ at the commit B1 measures; no C++ engine change until B1 closes**; C++ defects stay `KD` in the register, including U-7 once ruled; cells that depend on a C++ fix (W4) wait for it | one C++ build identity across campaigns; directive section 5 |
| OD-8 | R640 time | **Two sessions of about 2 h after B1's R640 work**, scheduled by cody | B1 is already in flight on the R640 |
| OD-9 | CRC-32C in Rust (X-13) | **No change now.** Both engines use the same table, so CRC cannot explain a difference between them. If profiling shows CRC dominates recovery or CPU in both, first try a safe slice-by-8 table; only if it still dominates, propose one fenced `unsafe` hardware CRC with a documented invariant and test (ADR rule), no dependency, and the same change offered to C++ after B1 | keeps the engines equal on this component and the crate's no-`unsafe` policy explicit |

## 10. Attempts to break this plan

- *"Stage A in process compares two different drivers."* True: `shard_bench` and `snc_bench` are not one program.
  Mitigation: in-process tables are labelled per-driver; the counted network table uses one client (`net_bench`)
  for both servers.
- *"C++ at `--group-commit-us 0` is not how C++ runs."* Both settings are reported; neither is called "the" C++
  number.
- *"A sync-bound device hides every engine difference."* Rule 10 and the tmpfs diagnostic make that visible
  instead of reporting "equal".
- *"Matching C++ architecture forces a port."* Only the dimensions in 5.2 are matched; internal choices stay Rust's,
  and any remaining difference is listed with its effect.
- *"Rust looks better because it lacks features."* Rust has no sessions, checkpoints or index; cells that would need
  them are not run, and recovery is compared without checkpoints in both.
- **Unresolved:** whether hosted-VM dm-log-writes on the Rust B-2 pipeline can show a missing sync as clearly as on
  the current synchronous flush (PR 255 found pre-written segments weaken the signal); checked when B-2 is designed.
