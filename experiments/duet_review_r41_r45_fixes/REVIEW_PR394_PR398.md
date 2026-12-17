# Duet review: PR #394 at 83750d38 and PR #398 at 88ab936b

Heads checked with `git ls-remote` at 19:25 UTC Dec 17: #394 83750d382f746e27f15bbd276170ba6e15a0cf93,
#398 88ab936b09e5a00b665de8d0e1f70e5fa46ed653. Both are based on 3c31cbf7. Main 570dfb57.
Engine used: a build of 3c31cbf7, the base of both PRs, plus test-only changes.

## #394 (test only, q4 undurable_bounded judged per shard): APPROVE at 83750d38
- CONFIRMED: h1_measurement passes, including the new cases without_waiter (fails),
  shard_over (fails) and summed_over (passes).
- CONFIRMED: q4_normal passed 6 of 6 runs on a 4-CPU container. Every run had without_waiter_max 0
  and shard_undurable_max 254-256.
- CONFIRMED: Fable's product mutant reproduced. With complete_local answering every LSN divisible by 8
  at once (shard.cpp:466), q4_normal fails undurable_bounded with without_waiter_max 35 and
  shard_undurable_max 283. Fable reported 34 and 267.
- CONFIRMED: the gauges the rule reads (wal_undurable, waiters_now and the rest of SHARD_KEYS)
  exist in include/snc/gauges.h.
- Note N1 (INFERRED from the code): the per-shard window check is close to vacuous. Answers with a
  waiter can't pass 256 under net_bench's closed loop, so `bounded` now mostly means at most 16
  undurable records with no waiter on any shard. That is the property that matters. But the slack is
  now 16 per shard, where the old sum allowed 16 in total.
- Note N2 (HYPOTHESIS): waiters_now also counts answers held for the standby, whose records are
  already durable. On a shard with E such answers, up to E + 16 waiter-less records pass the free
  check. The window check still caps it, and drained allows excess in at most 20% of samples.
  Not blocking. An explicit per-shard excess term would close it.
- Not covered: Fable's separate `granted` failure under CPU burners. I didn't run TSan.

## #398 (test output only): APPROVE at 88ab936b
- CONFIRMED: authority_id against a dead peer now raises "no lease authority identity after 1 s:
  snc_ctl exit 1, stdout '', stderr 'snc_ctl: no lease authority answered'".
- The test_health change prints each witness's exit status and output, then re-raises, so the
  failure stays a failure. Proc has .p and .text() (test_health.py:114).
- Not run: test_health itself.
