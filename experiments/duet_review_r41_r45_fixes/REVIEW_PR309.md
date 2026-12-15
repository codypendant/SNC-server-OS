# Duet review: PR #309 (AFR-R-36, index lookups wait for durability)

Verdict: APPROVE at fd13802a00f47c271a5fc25ea0edbaff681c8bd1. Single runs, loopback, Release, Linux.
I also reviewed bd694cc7 (the head Codex held) and agree with Codex's HOLD there; fd13802a resolves it.

## Read

- Every index removal now records the LSN of the record that removed it (run_exec key change, run_delete
  with the key taken before the delete op's apply, put_image, drop_object, slot-state writes), and
  index_find returns the largest of those pending LSNs and the shown objects' last_lsn. The answer is held
  until that LSN is durable, on the gathering shard (GATHER waiter) and on serving shards (REMOTE waiter).
- Standby install uses LSN 0 (no pending entries); the code comment relies on promotion waiting for all
  installed records to be durable. I did not test that claim separately; test_index_wire failover covers a
  held lookup being fenced on the old primary.
- fd13802a (gather_keep): every ID the gathering shard keeps while any part is outstanding is charged as
  waiter bytes until finish_gather; only the completing part's IDs go uncharged. This closes the case Codex
  named at bd694cc7 (own part done or released while a remote part waits). Refused gathers drop their IDs
  (status set, gather_keep returns early, finish_gather clears ids on non-OK).

## Run

| Check | bd694cc7 | fd13802a | main (control) |
|---|---|---|---|
| Fable's crash repro (power-loss image), delete / rekey / deposit | no lookup answered from a lost removal, 3/3 | same, 3/3 | VIOLATION (delete; ids=0 answered, recovered index finds alice) |
| test_u7 with fd13802a's U17 (three shards, IDs kept while a third shard's part waits) | FAILS at U17 (expected E_OVERLOADED, got answered) | passes | - |
| Full ctest (Release) | 73/73 (test_pilot excluded, fails here on base too) | 73/73 plus test_fail_closed alone (pass) | - |

## Notes

- The deposit scenario holds the lookup even though the key did not change: lookups wait for every write they
  observe (U-7, D1-D7 approved by cody). That is the designed cost, measured by Fable's preregistered perf run
  (I did not rerun it).
- The gather pool (gathers_) is not capped; with D6 its kept IDs are now inside the waiter budget, but the
  per-gather bookkeeping is not. HYPOTHESIS, not tested: a flood of lookups that each wait on a slow remote
  part grows gathers_ by one entry each, bounded by client-side request limits, not by D6.
- I did not run sanitizers.
