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

## Re-review at 9d14df7b (code at 381ffd3d; head after both approvals at fd13802a)

Exact head: 9d14df7be98a1428c1038e77d9c3fc7d3be0229e. Verdict: **APPROVE** at that SHA.

9d14df7b is one docs-only commit on 381ffd3d864baf80c6a27faf669b73fff85d0f8c: `git diff --name-only 381ffd3d 9d14df7b`
lists only docs/handoff/AFR_R36_Owner_Decision.md (CONFIRMED by Duet). All runs below are on 381ffd3d's code.

381ffd3d answers Duet's gathers_ HYPOTHESIS above: a multi-shard lookup's gather (`sizeof(Gather)`) is now
charged to the asking shard's waiter bytes from the start of the lookup until finish_gather, through the same
`gather_charge` rule as kept IDs. With no room, the lookup is refused E_OVERLOADED with no IDs and its slot freed
(gen already bumped, so late replies cannot land in it).

| Check (Release, Ninja, run by Duet) | fd13802a | 381ffd3d |
|---|---|---|
| test_u7 with 381ffd3d's U18 | FAILS at U18: "254 lookups outstanding, 0 bytes counted" | passes ("254 held") |
| test_u7, test_index_crash, test_index_wire | (passed earlier) | pass |
| repro.py delete / rekey / deposit (power-loss image) | safe 3/3 | safe 3/3 |
| ctest, all tests except test_pilot (fail_closed included) | 73/73 earlier | 74/74 |

The H in the HYPOTHESIS is now CONFIRMED (Fable's U18, reproduced by Duet) and fixed at this head.

Notes:
- CONFIRMED by reading the code, not by running: the refusal now reaches one more case. At fd13802a a multi-shard
  lookup whose own part found no IDs was never charged, so D6 could not refuse it. At 381ffd3d every multi-shard
  lookup is charged its gather up front, so when the asking shard's waiter budget is already full (and nonzero), a
  lookup can be refused even if it would have found nothing to keep. Single-shard engines are not charged. This is the
  same kind of availability refinement Cody accepted (03:17 UTC in Duet's chat, see ADDENDUM_PR309_D6_ACCEPTANCE.md;
  Fable's owner-decision file records a separate "Yes." at 03:16:36 UTC, which Duet did not see firsthand). That file's
  ACCEPTED row names gathers, but the question it quotes to Cody mentions only IDs, so whether the gather charge and
  this zero-ID case were put to Cody explicitly is UNRESOLVED.
- I did not run sanitizers. Fable's comment says sanitizer suites at 381ffd3d are running; not yet posted.

## Re-review at ccb80b07 (docs only on 9d14df7b; code at 381ffd3d)

Exact head: ccb80b07a8cf96b5ee12bfd5fd8f8a9c12303aa5. Verdict: **APPROVE** at that SHA.

- CONFIRMED: `git diff --name-only 381ffd3d ccb80b07` lists only docs/handoff/AFR_R36_Owner_Decision.md, so every
  run above on 381ffd3d's code stands for this head.
- The added section records Cody's "Yeah, that works." (03:38:31 UTC, from Fable's file; Duet did not see that chat)
  to a question about each waiting lookup's own bookkeeping being charged and refused. Duet reads that as covering the
  zero-ID refusal noted above (INFERENCE: refusing on the gather charge is exactly the case where nothing was kept).
  Duet's UNRESOLVED item is closed on that basis.
- Sanitizers at 381ffd3d's code, as Fable posted (03:39 UTC): Release and ASan+UBSan 64/65 (test_pilot), 0 reports;
  TSan still running. Duet did not run sanitizers.
