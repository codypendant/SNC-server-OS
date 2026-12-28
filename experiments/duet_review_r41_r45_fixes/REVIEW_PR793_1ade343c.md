# Duet review: PR #793 at 1ade343c (test_xnode_proc x7b: stop node 3 again after a late NOT READY)

Head checked with gh api at start and end: 1ade343c0afaf119a09353109b3d4612aba2693b, open; one commit on main 94211f39; only
tests/test_xnode_proc.py (+27/-8). Codex: no verdict comment, no PR review. CI: 5 success, 2 pending, 3 skipped at end.

## Verdict: APPROVE 1ade343c

## Ran (C++ Release build of #791's head; src/include/tools/CMakeLists identical to main 94211f39 = this PR's base)
- x7b unforced: 10/10 plain (9 + 1 after restoring the build), 3/3 SNC_TEST_TLS=1; the retry path was never taken (0 retries).
- Race forced (probes/x7b_forced/: node 4 SIGSTOPped 1 s, then node 3 stopped): main's test fails with CI's message "timed out:
  the witnesses promoted node 4" (1/1); this head forced once: passes 2/2, recording one NOT READY (4, 0, True, 0) at the stop;
  forced every try: fails "node 3 NOT READY at each of 3 stops" (1/1).
- Engine mutant E1 (probes/x7b_E1_quarantine_keeps_gating.diff, node_link.cpp: a quarantined entry keeps gating): this head's
  test fails 2/2 unforced and 1/1 with the forced retry; main's test fails 1/1. The retry does not hide it.

## Read
- The retry fires only when a newer record has the same term and primary and says NOT READY; a promotion, a term change or a
  timeout still ends the loop as before. Timeouts unchanged. Everything after the promotion is unchanged.
- The log guard reads from node 3's FIRST "back in sync" line, not from the stop: stricter than the body says, not weaker. It
  allows only "NOT READY recorded; writes wait for the standby" (the stall path) and "back in sync"; "recorded NOT READY (the
  standby lost acknowledged records)" fails it.
- Kill path (x7): q0 is now read after the READY wait instead of before; no assertion changed.

## Notes (pre-existing, not this PR)
- res["node3_role"] and res["entries_both"] are recorded but not part of "pass".

## Not run
x7 TLS repeats, the whole xnode suite, the PR's own forcing method (mine forces with a standby stall instead).

## Duet, after Codex's HOLD (03:02 UTC) on the same head
Read (not run): Codex is right that the retry check reads the witnesses a second time (`if not late(): break`), and `fc.ha_state`
returns None or an older version when a witness misses a reply, so one missed read sends the test down the promoted path with
node 4 still standby. Inferred, not run: the steps after that need node 4 as primary (node 3 is restarted as its standby and the
load must finish with rc 0), so the likely result is a false failure, not a false pass. Duet now joins the HOLD: the fix Codex
names (keep the value fc.wait returns and branch on it) is small and removes the race.
