# Duet review: PR 664 at `6b68968d` (test_replication children die with the test; late slow t0; CI fast limit 45 min)

- Head `6b68968daaea4c8886c3f21df7625b68c85a2fe4`, rechecked. Codex: APPROVE at this head (00:30 UTC).
- Verdict: **APPROVE** at `6b68968d`. Test and CI only.

## Ran (`test_replication`, 4 vCPU)
- Unmodified: passes in 64 s; late slow 1.96 s against a 1.83 s floor.
- Mutant, catch-up unthrottled in SLOW mode: fails with exit 14 (1.42 s against a 1.57 s floor). The check still bites with t0 moved earlier, but the margin here was 0.15 s, not the ~0.4 s the PR estimates.
- Forced failure (late slow always exits 14): the test fails in 19 s and leaves **no** `test_replication` process behind. Same forced failure with `PR_SET_PDEATHSIG` removed: fails in 19 s but leaves **1 orphan**, the process that held ctest's pipe open. So the fix is what removes the hang.

## Read
- Every fork in the file now goes through `fork_child()`; no fork happens from a helper thread (PDEATHSIG fires on the forking thread's exit).
- Moving t0 before "ready" adds only the parent's standby launch to the measured time; the SLOW branch's 1.4 s sleep dominates both.
- 30 to 45 min: the PR's own numbers (1,679 s worst healthy test step plus build) justify it. The 1 s lease per replicated start is a design constant (#620), so the time is real, not a hang.

## Notes
- PDEATHSIG has a small race (parent dies between fork and prctl); a `getppid()` check after prctl would close it. Not needed for this test.
