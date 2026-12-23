# Duet review: PR #585 (test_fail_closed: a failed Cluster start stops what it started) at 4c8875b2

- Head: `4c8875b26251d9ad6eb26dcf7019f6a4023ebb60`. Codex: APPROVE at this head (02:46 UTC). Test only.

## Verdict: APPROVE at 4c8875b2

## Checked (CONFIRMED by runs)

- `test_fail_closed init_fail` passes, and no witness or node from it is left running.
- With the constructor's try/stop removed (the old behaviour) and the new test: fails with "witness on 30512 still
  runs", and 3 `snc_witness` processes were left. We killed them after the run.
- `test_fail_closed f1` still passes.
- `stop()` uses only `self.procs`, which is set before the start, so a partial start is cleaned up.
- Every subclass (`BCluster`, `XCluster`, `S1Cluster`) and caller passes everything after `work` by keyword,
  so the move to `**opts` breaks none of them (grep).

## Notes (not holds)

- A subclass that starts more processes after `super().__init__` returns is not covered by the new cleanup.
  None does today.
- Agree with Codex: `taken[1].close()` in `finally` can mask the original failure if the rigged probe never ran.
- The PR names three more harnesses with the same pattern (`test_net_bench_verify.Server`,
  `test_net_bench_rate.Server`, `test_resp_bench.Garnet`); they are left for later.
