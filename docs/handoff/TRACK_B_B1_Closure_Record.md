# Track B B1 closure record (CLOSED)

**Status: CLOSED.** cody approved closure on 2026-12-13 01:29:39 UTC ("Yes, I approve.",
`TRACK_B_B1_Closure_Owner_Decision.md`) after Codex recommended it (`TRACK_B_B1_Codex_Final_Review_273_274.md`). The
C++ benchmark pin is lifted. Codex's final assessment of 2026-12-12 (`TRACK_B_B1_Codex_Final_Assessment.md`) asked
for this record.

## 1. Classification
**B1: QUALIFIED NARROW — numerical PASS thresholds exceeded** (Codex, 2026-12-12). The frozen PostgreSQL rule
caps a PASS at NARROW; the formal outcome is not PASS, and the frozen rule is unchanged.

## 2. Capacities and ratios (FACT)
| Point | SNC Profile A | PostgreSQL 18 PG-11 | Ratio | Frozen threshold for PASS |
|---|---|---|---|---|
| 0% transfers (50% reads, 50% deposits) | 214,323 ops/s | 20,885 ops/s | 10.26x | ≥ 2.0x |
| 20% transfers (40/40/20, probed full settlement) | 106,576 ops/s | 11,325 ops/s | 9.41x | ≥ 1.0x |

Each capacity: three confirmation runs passed at that rate; 0 errors, 0 rejections, drained, backlog within 8,192,
conservation ok in every run; read and deposit p99 ≤ 1 ms; at 20%, settlement misses within floor(0.01 n), 0 skipped
probes and probe reads within 3% of B. Failed and passing runs are all kept.

## 3. The window deviation (FACT, stays visible)
- The frozen rule gives every system at a point the same confirmation window T, the largest any needs. The runner
  computed T per system: SNC's 20% confirmations ran 120 s, PostgreSQL's 133 s. The 0% point is unaffected (both
  120 s). Bisection steps are 120 s for both, as frozen.
- Codex: a real protocol deviation; non-material to the broad performance finding at 9.41x; **exact common-window
  compliance was not demonstrated**, because SNC's 133 s result was not measured. cody (2026-12-12 21:16 UTC): "I'm
  not worried about 133 seconds versus 120." No rerun was made and nothing was recalculated.
- The runner is corrected prospectively in PR #273 (`--peer`). That does not validate the recorded windows.

## 4. Evidence provenance and identities (FACT)
| Search | Evidence branch | Commit | Session (UTC, 2026-12-12) | Record |
|---|---|---|---|---|
| snc-0 | `r640-dc1-b1-snc-0` | c364f4a | 16:11 to 16:52 | `B1_SNC0_RESULT.md` |
| snc-20 | `r640-dc1-b1-snc-20` | 2bb5635 | 17:23 to 18:05 | `B1_SNC20_RESULT.md` |
| postgres-0 | `r640-dc1-b1-postgres-0` | cff7c0c | 19:08 to 19:40 | `B1_POSTGRES0_RESULT.md` |
| postgres-20 | `r640-dc1-b1-postgres-20` | 684d949 | 20:02 to 20:34 | `B1_POSTGRES20_RESULT.md` |

- Every search ran at main 25316b6, tree clean, `bench/b1.py` sha256 fe9ef198…, card TB-B1 rev 3 (PR #252, merged
  d0f7369, Codex-approved), criteria `CRITERIA.md` as frozen at 833ef22 with amendment 1 (B2) and amendment 2 (A3,
  B1; cody 2026-12-11).
- SNC: no engine change since the freeze 833ef22; `snc_server` sha256 12d60391…, `net_bench` sha256 d541b28a…,
  Profile A arguments as recorded in each identity file.
- PostgreSQL: 18.7-1.pgdg24.04+5, `postgres` sha256 df805747…, `resp_bench` sha256 ee826a11… (both equal to TB-S2's
  and TB-S3's); PG-11 (8 connections, shared_buffers 8GB, commit_delay 50, commit_siblings 5) confirmed in effect in
  every run. PG-11 was selected from 12 screens (TB-S3, Codex-approved, PR #261).
- Host: R640, 72 CPUs on `performance`, numa_balancing 0, idle flush baseline recorded per session; root steps by the
  R640 Claude with `sudo -n` under cody's rule of 2026-12-06.

## 5. What B1 did not test
- **No recovery testing was part of B1.** B1 measures capacity at SLO only; there was no crash, kill or recovery run.
- No replication, failover or multi-node configuration: SNC ran Profile A, one node, LOCAL_DURABLE.
- The non-gating Zipf 0.99 point is unavailable (PostgreSQL's pinned client has no Zipf option). Garnet is excluded
  (cody, 2026-12-02). The diagnostics `baseline_server` and Garnet `FileStream` were not run.

## 6. Remaining limitations (INF unless marked)
- One host, one session per search, clients on the same host over loopback. Capacities have 5% bisection resolution.
- FACT: the clients' probe draws are fixed by constant seeds, so reruns repeat the same probe sample; A3 was needed
  for the 20% floor steps.
- Both systems' capacities are set by the deposit p99 tail; the result says nothing about other operation mixes,
  data sizes or hardware.
- Durability of each configuration was qualified with `dm-log-writes` on hosted VMs and by flush evidence on the
  R640; the R640 SSD's power-loss protection is unverified.
- Known open C++ correctness defects (AFR-R-33, U-7, AFR-R-34 M1 and L1) are present in the pinned engine. B1's
  single-node workload had no failover and no rejections, so INF: none of them was exercised, but B1 is no evidence
  about them either.
- As Codex states: the results do not establish that SNC is universally faster than PostgreSQL, production-ready, or
  conformant to the full durability contract.

## 7. Approval asked of cody (given 2026-12-13 01:29:39 UTC)
Approve formal B1 closure on this record. On approval: B1 is closed, the C++ benchmark pin lifts, and the post-B1
integration plan (`POST_B1_CXX_INTEGRATION_PLAN.md`) can start under its own gates. No other change
follows from the approval.
