# Duet review of PR #800 at d79f24cf

Head: d79f24cf01119eb4ef60ba27150cb123ca4a8a33, checked with gh api at the start and the end. The PR is open. It changes only tests/test_health.py (4 lines).

Codex: "Codex independent review at `d79f24cf…` — APPROVE". Codex checked synthetic traces only and ran no processes.
CI at this head: "rust witness against C++" failed twice, in test_two_copy t11 and then in readiness_is_decided_alike, as the PR comments say. Every other job passed or was skipped. I did not look into those failures.

## Verdict: APPROVE, with one note

The change does what it says. The loss the PR discloses (case B) is real: I ran it and nothing else in T1 or T3 catches it. A second loss is not in the PR (case C3). Please add it to the PR text.

## Ran (Release, -j2, snc_server, snc_witness, snc_ctl, net_bench)

| Case | New test (d79f24cf) | Old test (d79f24cf~1) |
|---|---|---|
| Head, T1 and T3, 3 runs each | 6 of 6 pass; after_stall_ms 0 | — |
| Control: mutant binary with no mutant on, T1 | pass | pass |
| A: shard never resumes (spins 100x) | T1 and T3 fail, but by TimeoutError in missing_on, before any check runs | same |
| A2: stall runs 2.5 s past the watch, then resumes | T1 and T3 fail on "progress did not resume" (4487 and 7467 ms) | same |
| B: resumes for 200 ms, then blocks for 1.5 s (T1) or 5 s (T1 and T3) | **pass** (after_stall 0; resumed True, missing 0) | fails (last 1253 to 1288 ms) |
| C1: stall_ms latched at its peak | fails (T1, T3) | fails |
| C2: stall_ms always 0 | fails on "did not report the stall" | fails |
| C3: stall_ms drops to 0 once, then climbs while the shard runs | **pass** (T1, T3) | fails (last 477 and 459 ms) |

In A2, "progress did not resume" is the only check that fails: resumed=True and missing=0. The acknowledged-batch check waits up to 15 s, so it does not notice a shard that stays blocked for seconds after the stall, and it does not catch B either.

## Attack and findings
1. B (disclosed): this line can no longer catch a re-block in T1 or T3. A re-block after the peak cannot outgrow the peak within the 1.5 s left in the watch, so the minimum after the peak is always taken from the brief resume. I ran this with 1 and 3 runs per case. No other check catches it.
2. C3 (not disclosed): if stall_ms stops tracking progress after a stall, it drops to 0 once and then climbs. The old T1 and T3 both caught that, and the new ones pass. stall_ms is diagnostic only. I am inferring that the only other tests that read it are test_gauges_admin and test_afr_r33, which look at it during a stall; I did not run them against C3.
3. T3 dropping `seq[-1] < 100` loses nothing more: it was the same condition as the old shared check.
4. Inferred: given CI's 1433 ms block at the end of T3, no rule based on the last sample can tell B from a slow disk. A stronger option is to lengthen the watch after the stall (for example to 3 s) and require most samples after the peak to be under 100 ms. This is optional.

## Not run
I did not run T2, T4 to T12, or the full ctest. I did not run TLS mode or a sanitizer build. I did not reproduce the CI disk block; I took the PR's table on trust.

Probes are in out/probes/: mutants.diff (env-gated SNC_MUT=A|A2|B|C1|C2|C3), run.sh, mut.py and the logs.
