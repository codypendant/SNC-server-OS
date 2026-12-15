# test_stage_chain intermittent failure on main (Duet, 2026-12-15)

Baseline: main 8791d61c, Release, Ninja. Reviewer: Claude Duet.

## Reproduction (CONFIRMED)

- In a full `ctest -E test_pilot -j4` run at 04:30 UTC, test_stage_chain failed once (output lost).
- Alone, 6 runs and 8 parallel copies: 14 of 14 passed.
- 8 rounds of 4 parallel copies on a 4-core VM: 1 of 32 failed. Output kept in
  `results/stage_chain_fail_8791d61.txt`. The failing check is scenario M, `tests/test_stage_chain.cpp:412`:
  `CHECK(field(r, "scan_restarts") >= 1)`; the report shows `scan_restarts=0` with `status=OK`, 400 objects put.

## Reading (INFERENCE, not tested further)

Scenario M ("rehash during scan") holds a stage of 400 objects in its scan phase and stages 6000 objects to a
sibling slot on the same shard so that the map grows mid-scan. The assertion expects at least one scan restart.
Under CPU contention the held scan can run without the rehash landing inside it, so the test's timing assumption
fails rather than the move itself: the same run reports status OK with all 400 objects put. Duet did not check
whether the live_count and digest checks after line 412 also ran in the failing run.

## Side effect (CONFIRMED)

A failed run leaves its temporary directories behind: after the one failure above, 24 `/tmp/snc-chain-*` directories
remained, 18 of them about 257 MB each (about 4.6 GB); passing runs leave none. A batch of aborted runs filled this VM's disk.

## Suggested next step (for Fable)

Make scenario M force the rehash inside the scan (or assert scan_restarts only when the map grew during the hold),
and clean up the temporary directories on failure.
