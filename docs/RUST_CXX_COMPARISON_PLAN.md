# SNC Rust/C++ architectural comparison plan (PROPOSED revision 4, authorizes nothing)

> **2026-12-27:** the build order, Stage C outline and per-increment gates below are replaced by
> [RUST_BUILD_PLAN.md](RUST_BUILD_PLAN.md) once cody accepts it (PROPOSED). The measuring rules (5.4, 6) stay in force.
> The matrix and register describe the engines as of 2026-12-12; the newer plan has today's inventory and ledger.

## 0. Status, authority and labels

- **Source.** cody's directive "SNC — Next Research Phase: Independent Rust Implementation and Architectural
  Comparison", 2026-12-10 05:22 UTC, filed verbatim in `docs/handoff/SNC_Rust_CXX_Research_Direction_20261210.txt`.
  This document answers its section 9, items 1 to 8, in sections 2 to 9 below.
- **What this is.** A bounded plan for review by Codex and cody. Not a result, not a decision, not a contract.
- **What it authorizes.** Nothing. No code, harness, run, Rust slice, contract change, change to B1, Track B
  `CRITERIA.md` or the C++ engine. Every stage and increment below is **PROPOSED** unless section 1 names an existing
  authorization that covers it. **Approving this plan authorizes no increment (R-0, A-1, B-1, B-2, B-3), no criteria
  freeze and no R640 campaign.** Each keeps its own gate: its own scope, review and owner yes (Codex's review of
  2026-12-11, section 6).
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
- **Revision 3** applies Codex's review of 2026-12-11 (section 6: HOLD, update the plan; filed verbatim in
  `docs/handoff/PR256_Codex_Review_20261211.md`) and the coordinator's notes on it, each checked against the PRs
  themselves: the matrix, register, gaps and decisions are updated from PR 257 (merged) and the open PRs 258, 259 and
  260; PR 255's numbers are restated as exploratory with their per-record normalization (6.1); reviewers are
  separated by independence (section 7); B-2 holds until U-7 is ruled (5.1, OD-5); the authorization boundary above
  is explicit. *(Superseded by revision 4:)* **The open PRs' proposals are not decided:** PR 258 (U-7 contract R-U7-1..5), PR 259 (AFR-R-33 repair
  design) and PR 260 (AFR-R-34 identity disposition) are each on Codex HOLD; this plan cites their evidence and
  treats their proposals as open.
- **Revision 4** applies Codex's review of 2026-12-12 (PR 256: HOLD, revision 3 stale; filed verbatim in
  `docs/handoff/PR256_Codex_Review_20261212.md`). It updates the baseline only: PRs 258-260 merged and their design
  directions accepted by cody on 2026-12-11 19:28 UTC (directions, nothing frozen); Rust U-7 merged (PR 264); Rust M1
  (PR 265) and the C++ branches (PRs 266-269) at their reviewed states (1.1). It separates accepted designs from
  independently verified implementations (1.1) and lists the remaining identity and history limits (section 4, item 8). The staged
  approach and every separate gate are unchanged.
- **Codex re-review of 2026-12-12** (filed verbatim in `docs/handoff/PR256_Codex_Review_20261212_Rereview.md`):
  revision 4 **APPROVED FOR DOCUMENTATION MERGE** at `55c3efd`, with stale PR states and baseline refreshed at
  integration (done below). Approval does not accept the plan's proposals and authorizes no Rust increment, criteria
  freeze or R640 run; the plan stays PROPOSED.
- **Baseline.** `main` at `7d90f4e` (PR 271 merged 2026-12-12 05:35 UTC; PR 265 Rust M1 merged 05:25 UTC as
  `6292ed7`; PR 270 `test_admin_loop` thread join merged 05:25 UTC). PR states checked on GitHub at 2026-12-12
  05:50 UTC; open heads cited as Codex re-reviewed them.
- **Labels** (`docs/ENGINEERING_PRINCIPLES.md`): **FACT** = read in this repository (file:line or test cited);
  **INF** = our inference from facts; **UNRESOLVED** = not known, with what would settle it.

### Recommendation in one paragraph

Approve the plan as a direction only; rule on U-7 before anything counted includes refusals and before Rust's
pipelined commit (B-2), which would expose it (U-7's direction is now accepted and Rust implements it, PR 264); let Stage A's measurement work and the three Stage B increments proceed
one separately authorized and reviewed slice at a time; run Stage A and Stage B counted cells together in one R640
campaign after Stage B, so cody's R640 time is spent once on engines whose commit architecture is comparable; keep
D-02 as research in parallel and label every result "pre-D-02". Stage C stays an outline until Stage B reports.

## 1. Existing authorizations (precise)

| Authorization | What it covers | What it does not |
|---|---|---|
| SNC-ADR-RUST-001, accepted 2026-11-15 (`docs/adr/SNC-ADR-RUST-001.md`) | direction: Rust-native production engine, C++ the behavioral reference, spec authoritative, differential testing | any implementation by itself (its Timing clause) |
| cody "Go.", 2026-12-10 00:51 UTC (`docs/handoff/RUST_Slice1_Owner_Decision.md`) | Rust slice 1 (one shard, execute, WAL, recovery, differential and crash tests), **and** resuming B1 | later slices, contracts, R640 runs, dependencies |
| cody "Yeah, continue with the Rust.", 2026-12-10 04:13 UTC (AGENTS.md log, slice 2 entry) | slice 2: run loop and server (2a), dm-log-writes and C7 fault tests (2b, PR 254 merged), benchmark (2c, PR 255 merged as exploratory) | anything after PR 255 |
| cody's request to verify an outside review (PR 257, merged `0948576`) | the two Rust fixes found there (half-closed client replies; lease after a superblock fallback), README, AFR-R-33 recorded | further Rust work |
| cody "Yes.", 2026-12-11 19:28:46 UTC (`docs/handoff/U7_Owner_Decision.md`, `AFR_R33_Owner_Decision.md`; `PR260_Owner_Decision.md` on PR 265's branch) | U-7 rules, M-U7, P-U7-1..3; the AFR-R-33 history-ID design and reseed-once rule; AFR-R-34 M1 and L1: all **as design directions, nothing frozen**. Rust U-7 fix as its own slice; C++ fixes on branches, merged only after B1 closes, each with three-way review | freezing any rule into the spec; merging any C++ change before B1 closes; claiming conformance before the regressions pass with independent review |
| This directive, 2026-12-10 05:22 UTC | this plan, as a document for review | "Do not begin additional implementation slices merely because they appear in this proposed roadmap" |

Everything in sections 4 to 8 beyond PRs 255, 257 and the 2026-12-11 correctness slices is PROPOSED and needs its
own owner yes (section 9).

### 1.1 Correctness baseline: accepted designs versus verified implementations

A design direction accepted by cody says what an engine should do. It does not make either engine conform. An engine
conforms only when its implementation has merged, the regressions named by the design pass on it, and an independent
reviewer (section 7) has approved it. States as of 2026-12-12 05:50 UTC (FACT: GitHub PR states; Codex's re-review of
2026-12-12 for verdicts):

| Item | Design (owner) | Rust implementation | C++ implementation |
|---|---|---|---|
| U-7 durable replies (R-U7-1..7, M-U7, P-U7-1..3) | accepted as direction 2026-12-11, not frozen; A-1 (follow-up on an undurable tombstone) UNRESOLVED | **PR 264 merged** (`3535052`), Codex APPROVE: every post-lookup reply waits unless `allow_undurable` or APPLIED; `rust/tests/u7.rs` 6 tests fail before, pass after; 11/11 negative mutations caught | PR 268 open (`a368689`), Codex **APPROVE, held for B1**: U10 covers LOCAL and REMOTE fencing, the six missed mutations are caught, differential test passes. Rebase and requalify after B1 |
| AFR-R-34 M1 (null ID on a non-OK create) | accepted as direction, not frozen | **PR 265 merged** (`6292ed7`), Codex APPROVE: a refused create consumes its ID and answers null | PR 267 open (`e7637c6`), Codex **APPROVE, held for B1**: "fenced near" regression covers forwarded creates. Rebase and requalify after B1 |
| AFR-R-34 L1 (mint only from fresh authority blocks) | accepted as direction, not frozen; AFR-G-01 unweakened and **not verified** until I-1..I-5 pass | not applicable (no replication, no clusters) | PR 269 open (`d5a2449`), **HOLD** (L1-D): L1-C fixed (multi-group without an allocator refused), but groups can name independent lease authorities that issue overlapping blocks (code inspection; reproduction required). Not before B1 closes |
| AFR-R-33 history continuity (history ID, group-aware catch-up, reseed once) | accepted as direction, not frozen; AFR-D-02 stays open | not applicable (group records refused at recovery, no replication) | PR 266 open (`ee804bc`), Codex **conditional APPROVE, held for B1**: protocol, migration and reseed tests accepted; remaining gates are B1 closure, the `test_admin_loop` TSan gate rerun (fix PR 270 merged), the combined integration commit, reconciling PR 269's lease-authority rules with its replication tests, and complete atomic groups at every disk catch-up endpoint (`read_stream_range` takes any LSN subrange). AFR-D-02 stays open |

Green CI on separate branches does not show their combination is correct: after B1 closes, the C++ changes are
integrated one at a time with CI and correctness tests at each resulting commit (Codex, 2026-12-12).

## 2. Capability and guarantee matrix (item 1)

Cell values: **impl** (implemented, with evidence), **impl (code)** (by code reading, no test pins it), **partial**,
**absent**, **defect** (known violation of the spec or contract). Clause IDs: `C1`-`C13` from the v0.1 spec's
crash-consistency rules (`docs/spec/SNC_v0.1_Object_Execution_Specification.md` section 12), `AFR-G-nn` from
`docs/SNC_GUARANTEES.md` (PROPOSED except where it says ACCEPTED). All cells FACT unless marked.

| Row | C++ (`src/`, `include/`) | Rust (`rust/`) | Evidence |
|---|---|---|---|
| ObjectID shape, minting from a lease | impl | impl | `rust/src/id.rs:5-18`; differential test (`rust/tests/differential.rs`) |
| C12 mint lease durable before serving | impl (code) | impl | C++ `engine.cpp:1066-1072`; Rust `rust/README.md` "Design", `tests/shard.rs` leases |
| AFR-G-02 lease never reissued after superblock fallback or rollback | partial: mints above every lease seen in recovered records (AFR-G-02 PARTIAL); R-23 UNRESOLVED | partial, since PR 257: `next_lease` = max(superblock, highest WAL lease + 1), regression test; a lease used only by refused creates leaves no record (AFR-R-34) | PR 257; `rust/README.md` U-5; `tests/shard.rs::a_damaged_newest_superblock_never_mints_a_used_lease_again` |
| ObjectID never reissued (AFR-R-34; M1 and L1 accepted as directions; PR 260 merged) | **defect on main** (E, 3/3 each): a refused create's reported ID is reissued (C1-C6, C3 and C4 with no fault); an **acknowledged** ID is reissued after a failover that lost its create (C7-C9; C8 under the default ungated sync degrade); B3d (inside a lease block, a deleted acknowledged object's ID re-minted) UNRESOLVED. Fix branches PR 267 (M1, approved, held for B1) and PR 269 (L1, HOLD for L1-D) | **impl** for refused creates (C1, C2): PR 265 merged, a refused create consumes its ID and answers null; C3-C9 not applicable (no replication) | `docs/AFR_LEASE_REUSE.md` (rev 3); 1.1 |
| C13 no init over existing data | impl (code) | impl; a crash mid-init leaves an unopenable dir (U-8) | C++ `engine.cpp:958`; `rust/README.md` U-8 |
| execute: two-phase validate/apply, version check (AFR-G-57) | impl | impl; validate and read-apply get `&[u8]` (no mutation by type) | `shard.cpp:609-621`; `rust/src/shard.rs:297-340`; differential test |
| Refusal statuses vs C++ | reference | match except D-1 (types 1, 2) | `rust/README.md` D-1..D-3 |
| C1 ack after durability, mutations | impl | impl; enforced by the `Pending`→`Reply` type | `shard.cpp:461-470`; `rust/src/shard.rs:211-260` |
| C1 default reads wait for the object's LSN | impl | impl | `shard.cpp:627`; `rust/src/shard.rs:322` |
| State-dependent replies wait for durability (U-7; direction accepted 2026-12-11) | **absent on main**: answered at once (crash repro 3/3); fix branch PR 268 approved, held for B1 | **impl** (PR 264, merged): every reply after the lookup waits for the object's or tombstone's last LSN unless `allow_undurable` or APPLIED; `durable` set per R-U7-6 | `docs/U7_REFUSAL_DURABILITY.md`; `rust/tests/u7.rs`; 1.1 |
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
| Atomic groups survive recovery and replication intact (AFR-G-06; AFR-R-33; direction accepted 2026-12-11) | **defect on main**, demonstrated end to end (E, injected sector-aligned tear): half a transfer reaches the standby, the promoted standby serves created money, an acknowledged sync-mode write is lost, failback passes; fix branch PR 266 conditionally approved, held for B1 | not applicable yet: no multi-record groups and no replication; a group record is refused at recovery | `docs/AFR_R33_DISPOSITION.md`; `experiments/afr_r33_torn_group/`; `rust/src/wal.rs:75`; 1.1 |
| Recovery: replay idempotent in LSN order (C11) | impl | impl | `tests/recovery.rs` |
| Checkpoints, WAL deletion (C5, C6, C10) | impl; checkpoint `max_lsn` too low for D-06 (recorded) | **absent**: segments never deleted (U-4) | `AFR_001_D06_BOUNDARY.md` item 7; `rust/README.md` U-4 |
| Group commit | impl: flush at 64 KiB or 50 µs, io_uring `RWF_DSYNC`, execution continues during a flush | partial: one synchronous `pwrite`+`fdatasync` per batch on the shard thread | `storage.h:139-140`; `storage.cpp:643-650`; `runtime.cpp:213-225`; `rust/README.md` "Server" |
| Segment preparation | spare segment allocated and synced off the shard thread | sparse file created at open/rollover on the shard thread | `storage.h:150-160`; PR 255 results README |
| Pinned run loop | impl (pinned workers, native runtime) | **absent** (D-8 context) | `docs/CPU_PLACEMENT_R1.md`; `snc_rs_server.rs` |
| Network replies | nonblocking: one `ConnSet` per shard, polled from the shard loop, output queued to 8 MiB | blocking writes from the shard thread (D-8); `APPLIED` replies wait for their batch (D-7); replies to a half-closed client were dropped until PR 257 (fixed, regression test) | `src/net/server.cpp:1-4`; `conn_set.cpp:9`; `rust/README.md` D-7, D-8; `tests/server.rs::a_half_closed_client_still_gets_every_reply` |
| Multi-shard, slot map (XXH3, 4096 slots), routing | impl | **absent** | `slot_map.h`; `object_id.cpp:15`; D-5 |
| Cross-shard dispatch over SPSC rings | impl | **absent** | `src/native/ring.h` |
| Secondary index (shard-local, cross-shard gather) | impl | **absent** (INDEX refused, D-6) | `shard.cpp:1271-1416`; `docs/ROUTING.md` |
| Transfers, durable follow-ups, settlement | impl (D.1, D.2 complete) | **absent** | `docs/TRANSFERS.md`; `docs/FOLLOWUP_INTAKE_DESIGN.md` |
| Shard-count remap at boot (C9) | impl; remap write order a recorded nonconformance | **absent** | `AFR_001_DURABILITY_CONTRACT.md` step 9a |
| Replication, HA, fencing, migration | impl with recorded gaps (`SNC_GUARANTEES.md` section 13), including AFR-R-33 and acknowledged-ID reuse (AFR-R-34 C7-C9) until PRs 266 and 269 merge and verify | **absent**; out of scope for this campaign | `docs/REPLICATION.md`; 1.1 |

Reading the matrix (INF): Stage A rows are all present in both engines except checkpoints, sessions and the commit
architecture. Stage C rows are all absent in Rust. Two rows favour Rust structurally (C4 window, sync at open); none
of the C++-only rows is a defect Rust should copy. On main, U-7 is fixed in Rust only and the refused-create part of
AFR-R-34 is fixed in Rust (PR 265) and open in C++ until PR 267 merges after B1; AFR-R-33 and acknowledged-ID
reuse are C++ replication defects that Stage C must not inherit.

## 3. Discrepancy register

Classes are cody's five. Each entry also gets the harness treatment of `SNC_GUARANTEES.md` section 15 (`EQ`, `ND`,
`KD`, `DUR`, excluded). Known C++ defects are never copied into Rust for parity (directive section 1).

| ID | Discrepancy | Class | Harness treatment | Next step |
|---|---|---|---|---|
| X-1 | Rust refuses mid-log WAL damage (C4) that C++ ends silently at in the newest segment | **C++ defect** (AFR-R-01 DEFECT) | `KD` for C++, required for Rust | none in Rust; C++ fix only under its own authorization, after B1 (section 9, OD-7) |
| X-2 | Damage in the last 2 MiB of the newest segment reads as a torn tail (Rust U-1; C++ for any size) | **specification gap** (D-02 unselected) | excluded from equivalence; listed every run | D-02 research item (section 4) |
| X-3 | State-dependent replies answered from undurable state (U-7); crash-reproduced in C++ (3/3) and the Rust `Shard` API | was a **specification gap**; direction accepted 2026-12-11. Now a **C++ defect** on main (fix PR 268 approved, held for B1); **Rust fixed** (PR 264) | the differential test no longer compares the `durable` flag on refusals (C++ still answers at once); `rust/tests/u7.rs` pins the rule | PR 268 after B1, then W4 |
| X-4 | C++ waits up to 50 µs for its group-commit timer at depth 1; Rust commits per batch | **accepted behavioral difference** (policy, not correctness) | `PERF` only; the timer value is stated with every result | Stage A runs both C++ settings (50 and 0) |
| X-5 | C++ `links_generation` store retried at run time | **C++ defect** (recorded, B7) | `KD`; not in Stage A/B scope | none now |
| X-6 | C++ recovery read `EIO` loops instead of a named refusal; Rust refuses by name (code only) | **C++ defect** (recorded, FM-5) | `KD` | Rust's refusal put under a real read fault in increment R-0 |
| X-7 | C++ checkpoint `max_lsn` too low for D-06 truncation | **C++ defect** against a PROPOSED direction | `KD`; Rust has no checkpoints yet | carried into Stage C checkpoint design |
| X-8 | C++ remap writes before its checkpoint record (step 9a) | **C++ defect** (recorded nonconformance) | `KD`; Rust has no remap | Stage C design input |
| X-9 | Both engines run on a buffered WAL when `O_DIRECT` is refused, reporting it but not refusing | **specification gap**: the contract puts a buffered WAL outside every guarantee, and a runtime refusal is only PROPOSED (`AFR_001_DURABILITY_DECISIONS.md`) | runs with a buffered WAL are void | gate in every run (section 5.4) |
| X-10 | C++ client types 1, 2 (sessions, slot state) answer `E_BAD_ARGS`, Rust `E_TYPE_MISMATCH` (D-1) | **accepted behavioral difference** until Rust has those types | `ND` | revisit in Stage C |
| X-11 | Rust syncs recovered segments at open; C++ does not | **accepted behavioral difference**, explained by the flush mechanism. FACT: every C++ WAL write carries `RWF_DSYNC` when `wal_sync` is on, on both the io_uring path and the synchronous `pwritev2` fallback (`runtime.cpp:211-233`, `storage.cpp:687`), and a new segment's header is written and `fsync`ed before use (`storage.cpp:560-565`); so a completed C++ write is already durable and there is no written-but-unsynced window to close. Rust writes and then calls `sync_data()` (`wal.rs:330`), so a process killed between the two leaves such a window; the sync at open closes it. INF: C++ has the window only after a write that failed or completed partly, which aborts (C7); a restart without a reboot can then read bytes that are on no stable medium (the FM-12 note in `AFR_001_DURABILITY_CONTRACT.md` names this for the buffered fallback). Those bytes were never acknowledged | `ND` for recovery time; reported | none; the C7 failed-write case is in R-0 |
| X-12 | Rust recovery 1.2-1.4x slower on VMs (PR 255) | **unresolved** (not profiled; suspects in PR 255 README; the table CRC is not a difference, X-13) | exploratory only | profile in Stage A before any claim |
| X-13 | CRC-32C implementation | **no discrepancy**: both engines use the same byte-at-a-time 256-entry table (`wal_format.cpp:22-27`, `rust/src/crc32c.rs`). Rust uses neither `unsafe` nor a library for it, so a hardware CRC would be a choice, not a language limit | `EQ` (same bytes) | OD-9 |
| X-14 | A torn atomic group is dropped by recovery but stays readable below the next LSN and is shipped by disk catch-up (AFR-R-33) | **C++ defect** on main, demonstrated end to end; history-fork fix PR 266 conditionally approved, held for B1. Not applicable to Rust today | `KD` for C++; Stage C requirement for Rust: complete-group continuity, not only tail agreement (Codex R33-A) | PR 266 after B1, with its verification list (1.1) |
| X-15 | A refused create reports a minted ID that can be minted again (AFR-R-34 C1, C2; C++ also C3-C6) | **C++ defect** on main; **Rust fixed** (PR 265 merged); M1 accepted as direction | `KD` for C++ until PR 267 merges | C++ PR 267 (approved, held for B1) |
| X-16 | An **acknowledged** (OK) ObjectID reissued after a failover that lost its create (C7-C9, C8 under the default ungated sync degrade); B3d inside a lease block | **C++ defect** on main: identity aliasing, distinct from loss; L1 accepted as direction; AFR-G-01 unweakened and unverified | `KD`; Rust has no replication | C++ PR 269 (HOLD, L1-D: independent lease authorities per group) |
| X-17 | `snc_rs_server` dropped replies to a half-closed client | **Rust defect**, fixed in PR 257 (regression test failed 10/10 before, passed 20/20 after) | closed | none |
| X-18 | Rust minted a used lease after falling back to the older superblock copy (C++ already minted above recovered leases) | **Rust defect**, fixed in PR 257 (regression test) | closed; residual is X-15 | none |
| X-19 | A refusal's `durable` flag: Rust says true once the reply waited (R-U7-6); C++ says false on every refusal | **C++ defect** until PR 268 (consequence of X-3) | not compared by the differential test until both conform | with X-3 |
| X-20 | Rust: an EXEC naming the create or delete op id, or an unknown op, at APPLIED is treated as not a mutation, so its error waits | **specification gap** (PR 264, UNRESOLVED: the U-7 rules do not decide it) | `ND` | next U-7 text revision |
| X-21 | A follow-up decides on an undurable tombstone (U-7 A-1) | **unresolved** (not fixed, not decided); C++ only today (Rust has no follow-ups) | excluded | Stage C design input |

## 4. Correctness gaps that affect comparison validity, in priority order (item 2)

1. **U-7, state-dependent replies.** Direction accepted 2026-12-11 (R-U7-1..7, M-U7, P-U7-1..3; nothing frozen).
   FACT: Rust conforms to its regressions (PR 264, merged, Codex APPROVE); C++ does not on main, and its branch
   (PR 268) is Codex-approved and held until B1 closes, then rebased and requalified. So a refusal still means
   different things in the two engines: refusal cells (W4) stay excluded from counted runs until the C++ fix merges
   and passes the same regressions. PR 268 also moves admission ahead of the lookup on every client mutation
   (M-U7), a hot-path change in C++ (INF), which is why OD-7 now takes the C++ reference after it.
2. **D-02 / U-1, end-of-log boundary.** Neither engine meets AFR-G-14(b). Both lack it equally, so a pre-D-02
   comparison is fair, but a watermark (option (a)) adds a synced write to the acknowledgement path, so every result
   is labelled **pre-D-02** and may not predict a post-D-02 engine. Prior-art corpus already in the repository:
   `docs/AFR_001_STORAGE_COMPARISON.md` (PG `minRecoveryPoint`, RocksDB, raft-engine, CTRL), `AFR_001_DURABILITY_CONTRACT.md`
   section 8 (PAR, etcd), the `AFR_001_D02_*` notes and X-2 preregistration (`docs/X2_PREREG.md`). **Proposed item
   (research only):** a short gap note on what the corpus does not yet answer for a single-node watermark; no
   selection (owner HOLD of 2026-11-16 stands).
3. **Identity: R-23 and AFR-R-34.** Neither changes a throughput or latency number; they decide whether "an
   ObjectID is never reused" can be claimed. M1 and L1 are accepted as directions. Rust M1 merged (PR 265); in C++, M1
   (PR 267) is approved and held for B1, and L1 (PR 269) is on HOLD for L1-D. Every identity claim stays UNRESOLVED in both
   engines until their implementations merge and verify (limits in item 8).
4. **AFR-R-33, atomic-group continuity.** Direction accepted 2026-12-11 (history ID, group-aware catch-up, reseed
   once). The C++ fix (PR 266) is conditionally approved and held for B1; AFR-R-33 is not fixed, and not called
   verified, until the integrated implementation passes its requirements (1.1). Stage A and B cells use no multi-record groups and no replication, so they are
   unaffected (INF). It still blocks any Stage C claim involving transfers or replication, and any C++ number used
   as a Stage C reference for those.
5. **C7 paths not yet faulted (U-6).** A sync failing after its write, later steps of segment creation, the sync at
   open. Required before a counted run claims "C7 equivalent". **Proposed increment R-0**: extend `c7.py` to those
   paths and to a recovery read error (X-6); same CI job, no engine change unless a defect is found.
6. **D-8 and D-7, blocking replies.** Network cells are not comparable until fixed (Stage B increment B-3).
   In-process cells are unaffected.
7. **U-2, real device cache and power-loss protection.** dm-log-writes on a VM loop device shows the sync is issued;
   it does not show the R640 SSD keeps it. Both engines share the device, so relative results stand; absolute
   durability claims on the R640 stay UNRESOLVED.
8. **Remaining identity and history limits** (none of these is closed by an accepted direction):
   - AFR-G-01 stays unweakened and **unverified** until I-1..I-5 pass on real code; B3d stays UNRESOLVED until the
     test that reproduced it passes (`PR260_Owner_Decision.md`).
   - L1-C is fixed on PR 269's branch; L1-D is open: groups in one cluster can name independent lease authorities
     that both start at 2^32 and issue the same block, so cluster-wide ObjectID uniqueness has no binding to one
     authority identity (Codex, code inspection; a two-authority reproduction is the next targeted task).
   - PR 269's recorded limits: authority replacement, witness-state rollback, startup and standby transitions.
   - R-23 (term, epoch and superblock rollback) open; AFR-D-02 (end-of-log boundary) open on owner HOLD.
   - AFR-R-33 unfixed on main; PR 266 still has to show complete atomic groups at every disk catch-up endpoint and
     pass its gates on the combined integration commit.
   - U-7 A-1 (X-21) unresolved; P-U7-1..3 are named exposures the direction allows.

## 5. Staged methodology and comparability (items 3 and 4)

### 5.1 Minimum Rust increments for a meaningful first benchmark (item 3)

Stage A needs **no engine change** beyond what is merged, only measurement (increment A-1) and R-0. Stage B needs
three increments, each its own slice, review and owner yes:

Unsafe code and outside libraries follow cody's principle (2026-12-24 02:58:12 UTC): "We just said we were going to have minimal unsafe code and external libraries. Minimal required. If we can get by with none, yes, we're going to. But that was not a hard rule." Earlier
revisions of this plan called "std only, no `unsafe`" a rule; it never was one.

| Increment | Scope | Why it is needed | Recommended form (INF) |
|---|---|---|---|
| R-0 | C7 coverage of the remaining paths; recovery read error | "C7 equivalent" is a precondition of every counted cell | test-only unless a defect appears |
| A-1 | measurement: create/delete and refusal mixes, p95/p99.9, CPU, memory, WAL bytes and commit counters, tmpfs diagnostic runs (5.4 rule 10) | the directive's Stage A metrics; PR 255 has none of these | extend PR 255's `shard_bench`/`bench.py` and add counters; no engine logic change and no benchmark-only switch in engine code |
| B-1 | pinned run loop: shard on one CPU, bounded queue from connection threads, configurable commit trigger (bytes or µs, 0 = per loop) | C++ is pinned with a timed commit; without it, every network number mixes scheduling with the engine | std first; any `unsafe` or library minimal and justified |
| B-2 | pipelined group commit: one flush in flight (C2), execution continues | the main architectural difference at depth > 1 (C++ io_uring) | U-7's direction is accepted and Rust conforms (PR 264), so the hold on B-2 is met; B-2 must keep `rust/tests/u7.rs` green with execution running during a flush, and add dm-log-writes judging of refusals (U-7 test plan item 16, deferred by PR 264 until replies are pipelined). A sync thread with `std::fs` first; io_uring only if measured necessary (it needs a library or `unsafe`: minimal and justified, as above) |
| B-3 | nonblocking reply path; `APPLIED` replies leave when applied (D-7, D-8) | makes network cells comparable | std first |

After each B increment the full correctness gate (5.4) reruns on the new commit before any number from it is used.
Each row above is a separate gate: listing it here, or approving this plan, authorizes none of them.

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

### 6.1 What exists already: PR 255, exploratory only

PR 255 (merged `1478458`, `bench/results/rust-slice2-20261210/README.md`) is **exploratory, not counted**: nothing was
preregistered, 3 reps on shared 4-vCPU VMs, and the engines differ in architecture (Rust lock step, C++ pipelined
with a 50 µs timer). FACT, as that README states after its correction:
- Disk-bound rows (depth 1 and 32) are within noise, except depth 1, where the C++ timer dominates; they say nothing
  about engine cost.
- Where the sync is not the limit (tmpfs, depth 1,024 and 4,096), C++ does more: 0.84x-0.97x for Rust; CPU per op
  Rust 1.17 vs C++ 1.08 µs (hosted VM, tmpfs, depth 1,024). Lock step versus pipelining is not separated from per-op
  code.
- **Recovery is normalized per million records replayed**, because the engines replayed different record counts:
  Rust 3-7% slower row by row on the hosted VM (rows with at least 0.5 M records), from 8% faster to 34% slower in
  the container; with few records Rust is faster per record, so fixed costs differ too. Run 1's "1.38x slower"
  compared runs with different record counts and is superseded.
- In its tmpfs rows Rust fell back to buffered writes and C++ ran with `--no-direct`. Rule 10 (5.4) requires the two
  engines' direct-I/O state to match and be recorded.

None of this is a Rust or C++ property, and none enters a counted result.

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
  implement the U-7 direction (C++ via PR 268, after B1); until then excluded, never compared across different
  contracts.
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
| Internal falsification | subagents of the implementing model (Claude Opus) told to break the change: source, tests and mutations, durability | findings fixed or recorded before the PR returns. **Not independent:** they share the implementer's model and context, so they count as QA, never as independent verification |
| Independent review | reviewers outside the implementing session: Codex (relayed by cody); the outside review verified in PR 257 (a Claude Duet session, per the coordinator); the coordinator's design review | each code change or proposed correctness fix gets at least one before it is called verified, and the PR names which ones ran. INF: the Duet review and the coordinator are also Claude models, so Codex is the only reviewer outside that model family |
| C++ reference | unchanged during B1; fixes only under their own authorization | X-1, X-5..X-9, X-14..X-16 recorded, not fixed here |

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
  achieved in Rust with std alone, and why.
- **Stage C** does not start without a new owner decision after the Stage B report.

## 9. Decisions for cody (item 8), each with one recommendation

| # | Decision | Recommendation | Why |
|---|---|---|---|
| OD-1 | Approve this plan as the campaign's direction (numbers stay PROPOSED until the criteria freeze) | **Yes, as a direction only**: it authorizes no increment, no criteria freeze and no R640 campaign | it is bounded, separate from B1, and starts nothing by itself |
| OD-2 | U-7 contract direction | **Decided 2026-12-11** as direction (`docs/handoff/U7_Owner_Decision.md`); nothing for this plan to decide | recorded for traceability |
| OD-3 | Authorize R-0 and A-1 (test and measurement only, no engine logic) | **Yes**, as two slices, each with its own go after the plan is approved | they are preconditions of any fair counted cell |
| OD-4 | Do Stage A counted runs wait for Stage B? | **Yes**: one R640 campaign after B-3 and the OD-7 C++ reference, covering A and B cells; VM-only exploratory Stage A before | saves R640 time and room heat; network cells are not comparable before B-3 anyway |
| OD-5 | Authorize Stage B increments | **One at a time, each by its own go**: B-1 first; B-2 after B-1's review (its U-7 precondition is now met in Rust); B-3 after B-2's review | the directive asks for separately reviewed increments |
| OD-6 | Order of D-02 vs Stage B | **Stage B first**, D-02 as a research note in parallel; all results labelled pre-D-02 | D-02 is on owner HOLD with deep dependencies (R-23, O-FLOOR); both engines lack it equally |
| OD-7 | C++ reference commit for counted runs | **The post-B1 integrated C++ head that contains the U-7 fix (PR 268)**, after its merge passes CI and correctness tests; no C++ engine change before B1 closes; open C++ defects stay `KD` | counted cells must compare engines under the same reply contract, and PR 268 changes C++'s hot path (admission before lookup). Revisions 1-3 recommended B1's commit; that would now compare a Rust engine with U-7 against a C++ engine without it |
| OD-8 | R640 time | **Two sessions of about 2 h, after B1's R640 work and after B-3 and the OD-7 C++ reference exist**, scheduled by cody | B1 is already in flight on the R640; earlier counted runs would compare unequal contracts |
| OD-9 | CRC-32C in Rust (X-13) | **No change now.** Both engines use the same table, so CRC cannot explain a difference between them. If profiling shows CRC dominates recovery or CPU in both, first try a safe slice-by-8 table; only if it still dominates, propose one fenced `unsafe` hardware CRC with a documented invariant and test (ADR principle), no dependency, and the same change offered to C++ after B1 | keeps the engines equal on this component and unsafe code minimal (cody's principle, 5.1) |

**Separate decisions and gates this plan depends on but does not make:** the C++ fixes PRs 266-269, each on its own
branch, held until cody closes B1 and then rebased and integrated one at a time with CI and correctness, recovery,
replication and sanitizer tests at each commit; L1-D on PR 269 and PR 266's remaining gates; AFR-D-02 (owner HOLD) and R-23 (UNRESOLVED). Their outcomes feed the matrix and
register; this plan neither presumes nor weakens them.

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
- *"The plan predates the newest findings."* Codex's 2026-12-11 HOLD; revision 3 folds in PRs 257-260 and marks
  every open proposal as open.
- *"An accepted design is treated as a fixed engine."* 1.1 keeps design, implementation and verification apart; no
  engine conforms to a direction until its regressions pass under independent review.
- *"Several reviews by the same model look like independent verification."* Section 7 counts them as internal QA only.
- **Unresolved:** whether hosted-VM dm-log-writes on the Rust B-2 pipeline can show a missing sync as clearly as on
  the current synchronous flush (PR 255 found pre-written segments weaken the signal); checked when B-2 is designed.
