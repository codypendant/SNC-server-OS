# Track B criteria: campaign dc1-trackb (B1, B2)

**Status: FROZEN.**
- The thresholds and scope were approved by cody at P-G1, 2026-11-22 03:16 UTC
  (`docs/handoff/PR186_Owner_Decisions.md`). Their source is `docs/DIRECTION_COMPARISON_PLAN.md` revision 3, which Codex
  approved.
- The open items are set below from `FREEZE_PROPOSAL.md` revision 3, which Codex approved
  (`docs/handoff/TRACK_B_Freeze_Codex_Review_3.md`). No threshold, SLO or tuning choice differs from what Codex reviewed.
- The freeze commit is the commit that merged this text to main; its SHA and this file's sha256 are recorded in
  `docs/handoff/TRACK_B_Criteria_Freeze.md`.
- After the freeze, a change is a new commit, reported next to the results.
- No comparative number exists at the time of the freeze.
- **Amended 2026-12-05 by cody (owner): A1 and A2 for B2, with interpretation I1. See "Amendments after the freeze" at
  the end; the rows they amend are kept as frozen above them.**

## Shared (plan 4.1)
| Item | Value |
|---|---|
| Host | R640, allocation PILOT-L, loopback, manifest captured first |
| Server cores | the same 8 physical node-0 cores for every system, hyperthread siblings idle |
| SNC profile | Profile A, LOCAL_DURABLE, one node, engine unchanged |
| Capacity at SLO | highest offered rate at which three confirmation runs each meet: p99 ≤ SLO, zero errors, application rejections ≤ 0.1% of operations, backlog within the limit, and the run drains |
| Bisection | 5% steps; a step runs 120 s and needs ≥ 600 probes where probes apply |
| Starting balance | 10^12 per account |
| Correctness | conservation check after two quiet rounds; a failed check makes the run invalid |
| Durability test | `dm-log-writes` over a loop device with `write_cache = write back` and `fua = 0`; fio positive and negative controls; 20 marks per configuration at about 25% of capacity; every candidate configuration tested before the R640 |
| R640 identity check | binary, config-file and command-line hashes of a verified configuration; a 10 s `blktrace` sample showing flush or FUA requests |
| PostgreSQL rule | a PASS against a PostgreSQL-gated benchmark is NARROW at most |
| Deciding boundary | full settlement only; debit acknowledgement reported only |
| Settlement probe | one durable read per probed transfer at intended send + SLO, reply due by + g, g = SLO/10; settled iff the balance ≥ expected balance (all earlier probe credits included) and, for PostgreSQL or Garnet commit steps, the issuer saw the commit return by the deadline; pass iff misses ≤ floor(0.01 n) |
| Probe budget | B = 0.2% of workload operations; f = B/x |
| Probe minimum | n_min = 3,000 per confirmation run |
| Window | T = max(120 s, n_min/(B·R)), capped at 600 s, the same T for every system at a point |
| Probe pool | max(1,024, probe rate × (SLO + g) × 10) accounts added to the 1M, never targeted by the workload |
| Low rate | below 2,500 ops/s, capacity is "below 2,500"; the verdict stands only if it holds over 0 to 2,500, else UNRESOLVED |
| Invalid runs | rerun once; twice invalid counts as failing; if the verdict would change had it passed, UNRESOLVED |
| Forbidden settings | Garnet `--aof-commit-freq` > 0 or no `--aof-commit-wait`; PostgreSQL `fsync=off`, `full_page_writes=off`, `synchronous_commit=off`; Restate `rocksdb-disable-wal-fsync` |
| Tuning budget | up to 12 documented configurations per baseline, reviewed by Codex before runs; one 30 s closed-loop screen each |

## B1: durable object execution (plan 4.2)
| Item | Value |
|---|---|
| Workload | 1M accounts, 16-byte keys, 200-byte values |
| Gated points | 0% transfers (50% reads, 50% deposits); 20% transfers (40/40/20, `--transfer 20 --reads 50`, `--xfer-local -1`) |
| Non-gating | Zipf 0.99 at 0% transfers |
| SLOs | reads and deposits p99 ≤ 1 ms; probed full settlement p99 ≤ 2 ms (g = 200 µs) |
| Gating order | PostgreSQL 18. Garnet is excluded by cody's decision of 2026-12-02 (`docs/handoff/TRACK_B_Garnet_B1_Owner_Decision.md`): its recovery can discard the whole AOF. It was listed as Garnet `Native`, Garnet `FileStream`, PostgreSQL 18 |
| Diagnostic (Garnet) | Garnet `FileStream`, reported only |
| Diagnostic | `baseline_server` |
| PASS | ≥ 2.0x at 0% **and** ≥ 1.0x at 20% |
| FAIL | < 1.3x at 0% **or** < 0.8x at 20% |
| NARROW | otherwise |

## B2: durable messaging between entities (plan 4.3)
| Item | Value |
|---|---|
| Workload | 1M entities, all transfers, cross-shard (`--transfer 100 --xfer-local 0`); uniform targets gate; Zipf 0.99 reported only |
| SLO | probed full settlement p99 ≤ 10 ms (g = 1 ms) |
| Gating order | Restate (request-response ingress), PostgreSQL transactional outbox |
| Recovery | `SIGKILL` of every process at 80% of the system's own capacity after 120 s of load; time to serve again, and time until all settled |
| PASS | ≥ 3.0x **and** time to settle after recovery no slower than the baseline's |
| FAIL | < 1.5x **or** time to settle after recovery more than 2x slower |
| NARROW | otherwise |

## Open items, set by the freeze commit
- [x] **Warm-up and drain:** 10 s of warm-up and a drain bound of 10 s after the window, for every system
  (`bench/pilot_plan.json` `warmup_s`, `drain_s`). A run that does not drain within the bound fails that point.
- [x] **Load shape and backlog:** 8 client threads at depth 1,024 per thread for every system. The backlog limit is
  8,192 operations (depth × threads), work owed plus in flight at the end of the window. Connections per client thread
  are a per-baseline tuning setting (`tuning.json`).
- [x] **Cores (PILOT-L):** server on physical cores 2, 4, 6, 8, 10, 12, 14, 16 of node 0; client on 18, 20, 22, 24, 26,
  28, 30, 32; housekeeping on 0 and 36; every SMT sibling idle. All of a system's processes run on the 8 server cores,
  PostgreSQL's backends and outbox workers and Restate's server with its SDK process included. Plan 4.3's one
  sensitivity run puts Restate's SDK on spare cores.
- [x] **SNC checkpoint for B2 recovery:** Profile A's approved configuration, unchanged (`bench/pilot_plan.json`
  `profiles.A.checkpoint`: `checkpoint_s` 60, `ckpt_pacing` on, `ckpt_window` 1, `ckpt_io` dsync, the other keys as
  recorded there). `bench/profile_check.py` refuses Profile A with any other value.
- [x] **Tuning configurations:** exactly the 36 in `tuning.json` (PG-01..12, OB-01..12, RS-01..12), enumerated before
  any screening; no other combination is run and none is added after a preliminary number. Each passed the dm-log-writes
  qualification (20 marks and their negative controls, 8 client threads) on the GitHub VMs with its effective
  configuration checked by `bench/identity.py --config` (`.github/workflows/qualify.yml`, `bench/durability/qualify.py`).
  Grounds for the cuts are in `FREEZE_PROPOSAL.md`.
- [x] **PostgreSQL outbox design:** `bench/results/dc1-trackb/OUTBOX_DESIGN.md` and `bench/postgres/outbox.sql`: one
  committed transaction debits and queues the credit; workers poll with a 1 ms idle sleep and take up to a batch with
  `FOR UPDATE SKIP LOCKED`, each round one synchronous commit; workers and batch per OB entry; no LISTEN/NOTIFY.
  Settled means the outbox is empty.
- [x] **Pinned versions:** `pins.json`, checked by `bench/identity.py` (exit 1 on any difference): PostgreSQL 18.7 PGDG
  `18.7-1.pgdg24.04+5` with libpq `19.0-2.pgdg24.04+1`; Restate 1.8.1 (release tarball and server binary sha256), Rust
  SDK 0.13.0, Rust 1.97.0. SNC, `resp_bench` and `net_bench` at the freeze SHA.
- [x] **Restate's settlement probe read:** the Acct object's shared `get` handler through the ingress, chosen before any
  R640 number for it. A value below the start plus every earlier probe credit, a non-200 reply, an empty body, `null` or
  a non-integer is a miss.

## Limitations carried with the freeze
- Durability is qualified on the GitHub VMs (dm-log-writes, `write_cache` write back, `fua` 0), not on the R640. The
  R640 SSD's power-loss protection stays UNVERIFIED (`TB0_RESULT.md`).
- The probe-read durability check (`snc.seen_bad`) runs on the VMs only. For Restate it has no separate negative
  control; it rests on that check and on Restate applying state only from its durable log (INF).
- Restate's mark check caps `default-retry-policy` `max-interval` at 1 s on the check server only, so credits that backed
  off while its service was down are delivered promptly; the load server runs Restate's default. The check waits until
  no invocation is pending before it reads.
- Restate configurations with 1,024 connections per thread overload the 4-vCPU VMs on some runs; RS-09 and RS-12
  qualified on their one allowed rerun.
- The R640 identity check also needs, per configuration, a 10 s `blktrace` sample showing flush or FUA requests, taken
  at that configuration's first R640 run.
- TB-1 (Restate's probe read under the B2 workload on the R640) has not run; its result is reported with the freeze
  record, not used to pick a read.

## Amendments after the freeze
Owner-approved by cody on 2026-12-05 at 21:18 UTC (`docs/handoff/TRACK_B_B2_Owner_Amendments.md`, verbatim), on Codex's
recommendation (`docs/handoff/TRACK_B_B2_Codex_Final_Review.md`). Before any R640 B2 run; no comparative number
existed. The frozen text above is unchanged; where it differs, these rows apply to B2. The freeze record
(`docs/handoff/TRACK_B_Criteria_Freeze.md`, sha256 of the frozen file) stays as it was.

| ID | Amends | Rule from 2026-12-05 |
|---|---|---|
| A1 (D1) | Shared: Bisection "≥ 600 probes"; Probe minimum "n_min = 3,000 per confirmation run" | A run is invalid for too few probes only below n_min − 3√n_min: at least 527 observed probes per 120 s bisection step and 2,836 per confirmation run. Probes stay random at B = 0.2%; the window T = max(120 s, n_min/(B·R)) with n_min = 3,000, capped at 600 s, is unchanged; misses are judged against the actual n (pass iff misses ≤ floor(0.01 n)). SLO 10 ms, g = 1 ms and every other threshold unchanged |
| A2 (D3) | B2: Recovery "after 120 s of load" | The SIGKILL aims at 130 s after the workload begins; a kill landing 120 to 140 s after it is accepted, outside that window the run is invalid under the invalid-run rule (rerun once). The actual kill time and every recovery measure are recorded. The 600 s bound to serve and settle after recovery is unchanged |
| I1 (D2) | B2: Recovery, PASS | Interpretation confirmed by the owner, not a change: when a system's capacity cannot be established (below 2,500 or UNRESOLVED), recovery at 80% of it is not comparable and is not run; the settle-time comparison for that pair is UNRESOLVED, and no PASS is awarded on missing recovery evidence |

### Amendment 2 (B1)
Owner-approved by cody on 2026-12-11 at 04:39 UTC, "Yes, I approve A3." (`docs/handoff/TRACK_B_B1_Owner_Amendment_A3.md`,
verbatim), on Codex's review B1-C (`docs/handoff/TRACK_B_TBS3_B1_Codex_Review.md`) and the analysis in
`docs/handoff/TRACK_B_B1_Probe_Amendment_Proposed.md`. Before any counted B1 run; no B1 number existed. It applies to B1
only. Amendment 1 is unchanged and still applies to B2 only.

| ID | Amends | Rule from 2026-12-11 |
|---|---|---|
| A3 | Shared: Bisection "≥ 600 probes"; Probe minimum "n_min = 3,000 per confirmation run", as applied to B1 | A B1 run is invalid for too few probes only below n_min − 3√n_min: at least 527 observed probes per 120 s bisection step and 2,836 per confirmation run. B = 0.2%, the window T = max(120 s, 3,000/(B·R)) capped at 600 s, the miss rule on the actual n (pass iff misses ≤ floor(0.01 n)), the skipped-probe and 5% budget checks, the 2 ms settlement SLO, g = 200 µs, the 1 ms read and deposit SLOs and every comparison threshold are unchanged |
