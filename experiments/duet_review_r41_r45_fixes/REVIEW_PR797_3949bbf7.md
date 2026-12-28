# Duet review: PR #797 at 3949bbf772c2e9b98d285d170790e5554994180c

test_two_copy t11: wait for the backlog instead of 0.2 s. Own commits d660ce81 and 24712fdc.

**The head moved during the review.** It was 24712fdc and is now 3949bbf7, which is 24712fdc plus a merge of #793's
head 7dbe9955. I checked this myself:
- The +/- lines match the author's comment.
- src/, tests/test_two_copy.py, test_health.py and test_fail_closed.py are identical between the two heads.
- The rest of the change is #793's test_xnode_proc x7b and one CMake test name.
#793's part was not reviewed here.

## Codex
HOLD at `6d2f517f`: the load threads leaked when the wait failed, and a missing gauge raised. The author answered in
24712fdc. There is no Codex verdict at 24712fdc or 3949bbf7.

## Verdict: APPROVE 3949bbf7 (the t11 change; #793's merged content is left to its own review)

## Ran (C++ built from the same src)
- t11 at 24712fdc: 8 of 8 pass, about 9 s each, with backlogs 1241, 1174, 1163, 1025, 1163, 1144, 1204 and 1174. t11
  from the 3949bbf7 tree: 2 of 2 pass (1149, 1092).
- t12, which also uses the new helper: 2 of 2 pass.
- Mutants of `src/core/shard.cpp`:
  - A drops `&& authorized()` from the execute follow-up gate (line 196). t11 fails 3 of 3 with probe, new deposit and
    others answered 9 instead of E_STALE, and the resend answered OK replayed.
  - B drops `|| !authorized()` from `followups_refuse` (line 432). t11 fails 3 of 3 with create and near-create
    answered 9, and the near-create resend answered OK.
  - In both mutants the failure comes after the backlog wait passed (>1024), so the wait does not hide the bug.
- Exit probe (`probes/t11_exit_probe.py`):
  - Backlog pinned at 0: raises "timed out: 1,024 follow-ups" after 23.7 s and leaves 0 non-daemon threads.
  - GAUGES answering nothing: raises "timed out: GAUGES of shard 0" after 13.7 s and leaves 0 threads.

## Attack / Read
- The wait cannot pass vacuously. `backlog()` retries only while the value is missing or empty, and `fc.wait` raises on
  timeout. `int()` of the returned string is compared with > 1024, and `refused()` asserts > 1024 again.
- The load stops on every exit path: try/finally sets `stop`, and the loop notices it within the 0.02 s socket
  timeout. The `create_here` calls and the thread starts come before the try. A failure there can leave at most
  threads that were already started (inferred, minor).
- The backlog has a thin margin: one run reached 1025, just above the threshold. It passed.
- `--replica-timeout-ms 5000` was added. The mutants show the test still finds the bug with it.

## Not run
- The TLS mode. Two runs with SNC_TEST_TLS=1 passed, but I did not confirm that variable turns TLS on for Pair, so they
  are not counted.
- Mutant C, the third condition (the near-create replay order).
