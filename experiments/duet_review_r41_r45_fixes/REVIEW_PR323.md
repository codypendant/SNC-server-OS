# Duet review: PR #323 (test_stage_chain hold fix)

Head reviewed: 694f6db3 (merge of main 8f7dbc42 into 5eef922). Baseline main: 8f7dbc42.

**Verdict: APPROVE at 694f6db3.**

## What the PR changes (CONFIRMED, read in the diff vs 8f7dbc42)
- `Engine::debug_stage_release()` added. A held final stage chain now waits on
  `debug_stage_cv_` until released, with `hold_ms` only as an upper bound.
- `debug_stage_stop()` sets `debug_stage_released_ = false` when arming, so a
  release from an earlier hold cannot leak into the next one.
- `debug_stage_pending()` (already on main) returns `debug_stage_armed_`, which
  `debug_stage_point()` clears under `stage_mu_` at the moment the chain reaches
  the stop point. The test's `Held::start` arms with 60000 ms and spins until
  `pending()` is false or the chain finished, instead of sleeping 150 ms and
  hoping the chain is inside the hold. `join()` releases, then joins.
- Temp dirs are removed in an `atexit` handler, so failed CHECKs no longer leave
  preallocated WAL segments in /tmp.

## Race review (CONFIRMED by reading engine.cpp at 694f6db3)
- There is a window between `debug_stage_point` clearing `armed` (first lock)
  and entering `wait_for` (second lock). If `join()` releases inside it,
  `released_` is already true and the predicate returns at once. No lost wakeup.
- In that window the chain does no stage work, so the test acting as soon as
  `pending()` is false sees the chain at the hold point.
- A chain that never reaches the stop point clears `armed` at its end, so the
  spin loop also exits on `st != -1`. No hang.

## Runs (CONFIRMED, this container, 4 cores, Release build, OpenSSL 3.5.10)
Load: 4 busy-loop processes plus a looping 200 MB O_DIRECT dd (probes/p44_stage_chain_load.sh).
- Control, main 8f7dbc42: 16 of 16 valid runs failed
  `test_stage_chain.cpp:412 CHECK field(r, "scan_restarts") >= 1`
  (rehash_during_scan, the scenario-M flake). Runs 12-16 of the first batch were
  void: the disk filled with WAL segments left by failed runs, so I discarded
  them and ran 5 more cleanly; all 5 failed the same CHECK.
- PR 694f6db3: 16 of 16 passed under the same load, with no /tmp dirs left.

## Limits
- One machine and one load shape. A passing 16 runs shows the hold now holds; it
  does not prove the test can never flake for another reason (UNRESOLVED, untested).
- The merge commit's other changes vs main (docs/handoff files) are older main
  content, not PR changes; ignored.
