# Claude Duet: PR #380 (test_degrade counts held answers) and CI flakes on main

Reviewer: Claude Duet. Date: 2026-12-17 (UTC). refs/pull/380/head = 079b9431
(ls-remote, just before writing). Built locally (Release, OpenSSL 3.5.10
static) in a worktree at 079b9431.

## PR #380 at 079b9431: APPROVE

It removes the wall-clock check from test_degrade and replaces it with a
per-shard counter, repl_waits, of answers held for the standby after they were
locally durable.

- CONFIRMED (code): the counter increments in release_waiters() only when,
  after the release loop, the front waiter is locally durable but still held,
  which given durable() is exactly "held for the standby's ack". It does not
  read a clock, so a slow fsync cannot trip it. The 0.2 s limit is gone;
  `after` is now only printed.
- CONFIRMED (tested): test_replication passed 3 of 3 runs plain and 3 of 3
  under tests/tls_variant.sh. test_degrade printed 0.001-0.003 s for the 64
  creates.
- CONFIRMED (tested, mutant M1): with `++repl_waits_` removed, test_gated
  exits 33. So a counter that never counts cannot pass silently (the positive
  control added in 079b9431 works).
- CONFIRMED (tested, mutant M2): keeping repl_hold_ true on degrade but letting
  durable() ignore the hold when degraded (same behaviour, different flag)
  still passes, as it should: the counter follows what is actually held, not
  the flag.
- Limit: a regression that keeps degraded writes held forever is caught by a
  hang (CI timeout), not by exit 11. Same as before the change.
- Note, INFERRED: the earlier commit 47c06538 failed CI with exit 13 (no held
  answers counted before the degrade). The likely cause is a slow start that
  used up the 300 ms timeout before the first writes, so nothing was held. That
  is a test assumption, not a counter bug; 079b9431 moved the positive check to
  test_gated, where the hold is certain.
- CI for 079b9431 was still running at the time of this review (fast tests
  green on one run; full suite in progress).

## CI flakes on main after #368 and #369 (FINDINGS against my own approvals)

I approved #368 and #369 on 24 of 24 local runs each. Hosted CI on main since:

| main commit | ci run | result |
|---|---|---|
| 987efd2f (after #369) | 49953054761 | test_xnode failed: line 650, X28 timed out ("counted replies and ENDs encoded into p's Out::buf behind full kernel buffers") |
| 48414212 | 49959185790 | success |
| 03af1f24 | 49966285735 | test_xnode failed: line 1331, "X26: quarantined 0.007 s after the last binding (T_release 600 ms)" |

- CONFIRMED (CI logs): X26 still fails on hosted runners after #369, in a new
  way: quarantine came 7 ms after t0, not around 600 ms. The earlier CHECKs in
  x26_not_bound passed (it was the not-bound trigger, not In-down or blocked).
- HYPOTHESIS (not tested): t0 is taken after p0.cut(), but under HOLD the
  binding may already have moved to the other member before the cut on a slow
  runner, so T_release was already running. #369 waits for an item to be held
  before cutting, which lengthens that HOLD window. Measuring t0 from the
  moment the binding actually leaves member m0 (or checking it is still bound
  to m0 at the cut) would separate the cases.
- CONFIRMED (CI logs): X28 has also failed once on main (timeout at line 650).
  I have not looked into X28.
