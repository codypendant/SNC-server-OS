# Duet review: PR #517 (lease blocks slice 3: grow one node on one witness to a pair) at 6cb044f9
Base 8d045e44 (#512 merged). First head d1628b38; final 6cb044f9 (test-only, answers Codex's HOLD on LB-T4b).
Head confirmed via the API before writing. Codex: HOLD at d1628b38, APPROVE at 6cb044f9 (05:25:52 UTC).

## Honest note
I had read d1628b38's ready() (connection refused or a short reply counted as NOT READY) and did not flag it; Codex
did. His HOLD was right: a dead witness could pass the negative control.

## Run here (RelWithDebInfo)
- **Witness guard, before and after:** main 8d045e44: a lone witness with --host 127.0.0.2 and no --peers starts,
  writes its state file and never answers `snc_ctl lease-authority`. This PR: exit 2, no state file. With
  `--id 0 --peers 127.0.0.2:P` it answers. 127.0.0.1 still works; 0.0.0.0 without TLS, "127.000.000.001" and
  "localhost" are refused by the existing checks; a --peers entry that doesn't match --host is refused. CONFIRMED.
- **test_lease_growth at 6cb044f9:** all five cases pass plain (t4, t4h, t4b, t4b_dead, t4c); plain and TLS passed
  at d1628b38 too.
- **Does the negative control catch the real regression?** I changed snc_server so `--leases` also fills the
  witness list (the readiness loop then runs): t4b fails because READY is seen and the standby is promoted. Caught
  for the right reason. CONFIRMED.
- Witness-guard breaks: letting any loopback host through is caught (t4c, plain and TLS). Also refusing 0.0.0.0
  survives: no test runs a lone TLS witness on 0.0.0.0. Small test gap.

## Notes (not blocking)
- Agree with Codex's nit: t4b_dead credits any AssertionError or OSError from grow(), including setup failures.
- Not shown by the design or the test: that the pair can fail over a second time (old primary rejoins as standby,
  READY again, second promotion). That is what Codex's "--witness on both members" argument rests on. INFERRED from
  source on #505, not run.

**Verdict at 6cb044f9: APPROVE.**
