# Duet review of PR 831 at 1a557ef424ff3388d06ce27040a9174a0191a13e

Head checked at start and end: 1a557ef4 (open). Base 96e6d59e (no src/include/tools change from 0b37706a, so the #829 build was used; FACT from git diff).
Codex: no verdict on the PR at end of review.

**Verdict: APPROVE.**

## Read
Test only. tests/test_two_copy.py: shard 0's standby link (proxies[3]) is cut before the load starts instead of 0.5 s after, so no follow-up counted on shard 0 can finish and the backlog cannot drop below 1,024 after it was measured (t11 "849", t12 no answer). t12's "drained" now waits for both shards at 0 instead of shard 0 < 1,024. No assertion relaxed, no timeout changed (FACT from diff).

## Ran (FACT-RUN, C++ witnesses, C++ Release)
- t11 + t12 at head: 9/9 PASS serially, 3/3 PASS with 4 busy loops on 4 CPUs. t11 held 1,025-1,216 follow-ups.
- Mutant M1 (refusal threshold at shard.cpp:196 raised to 8x1,024): t12 FAIL 2/2 (deposit admitted, no answer in 10 s at line 882). The test still catches a missing load refusal.
- Mutant M2 (`&& authorized()` removed at shard.cpp:196, so a cut-off primary refuses for load): t11 FAIL 2/2 (probe, new deposit got status 9, not E_STALE). The test still catches what it guards.

## Findings
- N1 (FACT-RUN): t11 held exactly 1,025 in 3 of 12 runs, one over the limit. refused() re-measures `held > 1024` twice; it passed every time, consistent with the claim that the backlog cannot shrink once the link is cut. If any counted follow-up could still finish, this would flake by one. Not seen.
- N2 (INFERENCE): the stricter "both shards at 0" could hang to 60 s if any background exchange keeps one shard non-zero; not seen (t12 ~7 s).
- Did not reproduce the original flake on main or the PR's forced stall.

Not run: Rust witnesses, TLS mode, side-by-side copies, CI.
