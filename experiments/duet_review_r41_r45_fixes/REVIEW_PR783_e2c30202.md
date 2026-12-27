# Duet review: PR #783 (AFR-R-59 ED-7) at e2c30202

- Head: e2c302020ab79e4c23498303b71a27ee61442e3f (checked at start and end, PR open). Base 8014f9fa.
- Codex: APPROVE at e2c30202 (static), posted in the PR thread; wording note (wrong-shard sequenced EXEC can still get
  E_NOT_OWNER, foreign slot E_MOVED, before authorized()) accepted by the author for the next push. Agreed: neither
  acknowledges a write.
- **Verdict: APPROVE e2c30202.** No blocking finding. Two notes below.

## Ran (FACT-RUN, this head, Release, 4-CPU VM)

| What | Result |
|---|---|
| tests/test_empty_primary.py, all 9 cases (both, degraded, rejoin, peer, nomaj, found, early, move, twice) | 9/9 OK |
| ctest test_replication | pass |
| test_resend_refusals (also uses replica_degrade_gated) | pass |
| test_promote_guard (g1, g6-g8, g11, g12, g14-g20, ctest) | pass |
| test_two_copy, test_baseline_ha, test_migrate, test_cluster, test_primary_lease, test_lease_witness, test_witness | all pass |
| test_restart_yield (ctest) | y16, y19, y20, y21, y17 OK; **yn1 failed once** under load (exit 5 correct, "ambiguous" text missing from captured output). Rerun alone 3/3 OK; remaining cases yread, y28, y28c, y688 run separately: OK. Judged a load-time output-capture flake in a standby path this PR does not touch (INF). |
| experiments/afr_empty_primary/early_window.py, 2 runs | 0/2 acknowledged; log shows "not on record yet ... no client is answered" |

Mutants (built in a separate worktree, restored after):

| Mutant | Result |
|---|---|
| M1 authorized() without the record check | killed: test_replication exit 61; early (OK and E_NOT_FOUND seen) |
| M2 record flag set after NOT READY with no SLOT read | killed by `twice` (node 1 accepted the write and hung; caught as a 3 s timeout, not a clean E_STALE assert) |
| M3 MOVE STAGE check removed | killed by `move` (the move completed: "DONE ... OK") |
| M4 weak: after a restart on a `-` record, skip only the SLOT read (`recorded = y1_v != 0 \|\| y1`) | **survived** (early OK) |
| M4b strong: same, and the engine marked recorded at start | killed by `early` (line 231) |

## Read (FACT-SRC)
shard.cpp authorized(); snc.h WitnessRecord/set_recorded/recorded(); engine.cpp wiring and withdraw(); snc_server.cpp
Y1 restart path, not_ready(), promotion guard and promote, witness loop log; migrate.h MOVE STAGE; new test cases.

## Attack
- Older-term record: SLOT check requires rec->term == eng.term(); a start whose record names this node at another
  term already exits 6. (FACT-SRC)
- Reads and admin before recording: client reads get E_STALE (asserted by `refuses`); STATUS works and shows
  achievable=wait. Acceptable: nothing was ever acknowledged. (FACT-RUN via tests)
- Record set, then witness majority lost: authorized() = record at term AND (alone OR lease), equal to the old rule once
  recorded; clear_alone keeps the term. (FACT-SRC; lease-witness tests pass)
- Two founders: `twice` passes; M2 shows the SLOT read is what stops the unnamed one. (FACT-RUN)
- Standby promoted in a never-recorded group: promote requires a majority SLOT naming this node at t (nullopt sets
  why), so it cannot happen; set_recorded comes after eng.promote, so a brief E_STALE right after promotion. (FACT-SRC)
- Startup cost: one SLOT read after the first NOT READY, 1.5 s per-witness timeout, serial; a hung (not refusing)
  witness adds up to 1.5 s each, only before first service. Author's 1.01 s -> 1.07 s figure not reproduced. (INF)

## Notes (non-blocking)
- N1 test gap: M4-weak survives. A restart on a `-` record that skips only the SLOT read is not caught by any test; the
  code is right (recorded stays false when y1_v == 0). Reaching it needs a record of the same space and term naming
  the other node, which the start check mostly prevents (INF). Doc 7 says this mutation class is caught; that holds
  for the strong form only.
- N2 compatibility (INF, not run): with every witness an older binary that lacks NOTREADY, a new group's primary now
  never serves (before: served under its lease). Restarts were already refused in that case (Y1 exit 5).

## Not run
TLS variants; full ctest; the author's cost measurement; probes for older-term return and majority loss after record
(code-read only); a probe for N1.
