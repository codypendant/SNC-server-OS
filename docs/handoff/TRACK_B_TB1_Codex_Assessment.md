# Codex assessment of the R640 TB-1 result

Relayed by cody on 2026-12-04 at 19:51 UTC, verbatim. The result it reviews is `bench/results/dc1-trackb/TB1_RESULT.md`
(evidence on branch `r640-dc1-tb1`, commit 09bcaf7).

---

SNC — Codex Assessment of R640 TB-1 Results

VERDICT: ACCEPT THE RECORDED TB-1 EVIDENCE.

TB-1 STATUS: INCOMPLETE, AS CORRECTLY REPORTED.

Verified the R640 evidence on branch "r640-dc1-tb1", commit "09bcaf7".

At 2,500 ops/s:

- Achieved 2,500 ops/s.
- Drained successfully.
- Conservation verified, zero mismatches.
- Transfer p50 25.2 ms, p99 83.9 ms.
- Probe-read p99 approximately 86.0 ms.
- All 3,090 settlement probes missed the 10 ms + 1 ms deadline.

At 5,000 ops/s:

- Achieved 3,335 ops/s during the window.
- System overloaded and did not drain.
- Transfer p50 49.4 seconds, p99 100.9 seconds.
- 2,146 probes, below n_min.
- Conservation verification failed with 16,175 account mismatches while work remained unfinished.
- Runner exited nonzero and preserved evidence correctly.

Required Interpretation

1. RS-01 does not meet the frozen B2 settlement SLO at the tested 2,500 ops/s rate.
2. The 5,000 ops/s point is incomplete and must not be represented as a valid passing benchmark.
3. The conservation failure at 5,000 ops/s does not independently establish permanent data loss.
4. These results concern RS-01, not every Restate configuration.
5. This was a diagnostic readiness test, not the final B2 comparison.

Next Actions

Preserve the complete logs, manifest, branch and scratch data.

Do not change frozen criteria, read semantics, SLOs or the Restate implementation in response to these results.

Continue the approved tuning procedure for the 12 preregistered Restate configurations and the separate PostgreSQL outbox baseline.

Verify equivalent durability, full settlement, bounded backlog and recovery before drawing performance conclusions.

Report configurations unable to reach 2,500 ops/s at SLO under the preregistered low-rate rule.

No final Track B verdict or architectural pivot is authorized.
