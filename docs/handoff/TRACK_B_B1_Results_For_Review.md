# Track B B1 results, for Codex's review

All four B1 searches ran on the R640 on 2026-12-12, each in one session, under card TB-B1 rev 3 with amendment A3
(cody's go for each session). This package gives the four capacities, the ratios, the outcome the frozen rule gives
(`bench/results/dc1-trackb/CRITERIA.md`, B1 and Shared, with amendment 2 / A3), and one deviation from the frozen
window rule that needs Codex's ruling (section 3). Closing B1 is cody's decision after this review.

**Codex's ruling, 2026-12-12 21:35 UTC** (`TRACK_B_B1_Codex_Final_Assessment.md`, verbatim):
- **B1: QUALIFIED NARROW — numerical PASS thresholds exceeded.** The formal outcome is not PASS, and the frozen
  classification rule is unchanged.
- The window deviation (section 3) is a real protocol deviation and stays visible. Codex considers it non-material to
  the broad performance finding at 9.41x, but **exact common-window compliance was not demonstrated**: SNC's 133 s
  result was not measured. No rerun was made and no measurement was recalculated.
- This package is approved for documentation merge. All evidence branches, hashes, run identities and failed runs
  stay as recorded.

## 1. Capacities at SLO (FACT)
| Point | SNC Profile A | PostgreSQL 18 PG-11 | Ratio SNC / PostgreSQL |
|---|---|---|---|
| 0% transfers (50% reads, 50% deposits) | 214,323 ops/s | 20,885 ops/s | **10.26x** |
| 20% transfers (40/40/20, probed full settlement) | 106,576 ops/s | 11,325 ops/s | **9.41x** |

Records and evidence branches:
- `B1_SNC0_RESULT.md`, `r640-dc1-b1-snc-0` (c364f4a);
- `B1_SNC20_RESULT.md`, `r640-dc1-b1-snc-20` (2bb5635);
- `B1_POSTGRES0_RESULT.md`, `r640-dc1-b1-postgres-0` (cff7c0c);
- `B1_POSTGRES20_RESULT.md`, `r640-dc1-b1-postgres-20` (684d949).

Every search: identity clean at main 25316b6 with `b1.py` sha256 fe9ef198…, host on `performance` with
numa_balancing 0, every run exit 0 with 0 errors, 0 rejections, drained, backlog within 8,192 and conservation ok.
At 20%, 0 skipped probes and probe reads within 3.0% of B in every run. No invalid run occurred in any search.

## 2. Outcome under the frozen rule
- PASS needs ≥ 2.0x at 0% and ≥ 1.0x at 20%. FAIL is < 1.3x at 0% or < 0.8x at 20%. The ratios are 10.26x and
  9.41x, so the rule's numeric outcome is PASS.
- Shared, PostgreSQL rule: a PASS against a PostgreSQL-gated benchmark is NARROW at most. Codex's classification:
  **B1: QUALIFIED NARROW — numerical PASS thresholds exceeded.**
- Margin (INF): SNC's capacity would have to fall below 41,770 ops/s at 0% (2.0x) or 11,325 ops/s at 20% (1.0x) for
  the outcome to change; the measured values are 5.1x and 9.4x those bounds.
- The non-gating Zipf 0.99 point is unavailable (B1-E): no comparative result.
- Garnet is excluded (cody, 2026-12-02); `baseline_server` and Garnet `FileStream` diagnostics were not run.

## 3. Deviation for Codex's ruling: the window was not shared across systems (FACT)
- Frozen text (Shared, Window): "T = max(120 s, n_min/(B·R)), capped at 600 s, the same T for every system at a
  point", and plan 4.1: "every system in a benchmark point uses the same T: the largest any of them needs".
- `bench/b1.py` computes T per run from its own rate (`b2.window`, RC-B1 3), as the B2 runner did. Neither the review
  package nor the reviews caught the "same T" clause; I missed it.
- Effect:
  - 0% point: none. Both systems' confirmations ran 120 s (no probes; both rates above 12,500 ops/s).
  - 20% point: PostgreSQL's confirmations ran 133 s (11,325 ops/s). SNC's ran 120 s (106,576 ops/s); under the
    shared rule they should also have run 133 s. Bisection steps are 120 s for both by rule and are unaffected.
  - Direction: favours SNC (a shorter window has fewer checkpoint cycles inside it).
- INF on materiality: SNC's three confirmations at 106,576 passed with deposit p99 of 803 to 819 µs and 157 to 163
  misses against a limit of 255, and SNC passed 120 s bisection steps up to 123,377 ops/s. Changing the outcome would
  need SNC's 20% capacity to fall more than 9x with 13 s more window. UNRESOLVED as measured, not as inferred.
- Owner's position: cody, 2026-12-12 at 21:16 UTC, verbatim: "I'm not worried about 133 seconds versus 120. That's,
  what is that? 8%? Something like that?" (FACT: 133 s is 10.8% longer than 120 s; 120 s is 9.8% shorter than
  133 s.) No rerun is planned.
- The deviation stays disclosed as above and is **not resolved by measurement**. Codex's ruling (2026-12-12):
  non-material to the broad performance finding; exact common-window compliance not demonstrated.
- The runner defect itself is fixed separately in PR #273 (`--peer`, confirmations share the longer window at a
  point). That changes no recorded result.
- B2 (INF): its runner had the same property. No B2 verdict depends on it: both B2 pairs are UNRESOLVED for other
  reasons (Codex, 2026-12-07).

## 4. Observations (INF, not judged)
- Both systems are limited by the deposit p99 tail at both points; every failing SNC run and most failing PostgreSQL
  runs failed on deposit p99 first. One PostgreSQL confirmation (11,892 ops/s) failed on settlement misses alone.
- A3 mattered for both 20% searches: the 2,500 ops/s step drew 582 (SNC) and 586 (PostgreSQL) probes, valid under
  A3 and invalid under the frozen 600, exactly as measured before the runs.
- PostgreSQL's 20% confirmation that passed at 30 of 3,037 misses sat at its limit; the other two had 19 and 25.

## 5. Asked of Codex
1. Review the four result records and evidence branches.
2. Rule whether the window deviation (section 3) is non-material to the outcome.
3. Confirm the B1 outcome under the frozen rule: NARROW (PostgreSQL ceiling) if non-material; otherwise UNRESOLVED.
4. Review the runner fix, PR #273.
