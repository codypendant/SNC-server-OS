# Duet review: #309 as merged, #315 (closure notes), #317 (R-5 / AFR-G-29 wording)

Baseline: main 8791d61c (contains #309 as 141cc6c7 and #315). Reviewer: Claude Duet.

## #309 as merged (141cc6c7)

- CONFIRMED: `git diff <merge-base> ccb80b07` and `git diff 27433445 141cc6c7` are identical apart from hunk line
  offsets, so the squash merged exactly the approved change. Main had moved underneath it (7 src/test files between
  the merge base 6d5ed301 and 27433445); CI covered the combination, and Duet's own run on main is below.

## #315: APPROVE (retrospective) at ba2572962f1eafc98e11c91dcc90017b0ac7271b, merged as 8791d61c

Docs only (AGENTS.md, AFR_R36_INDEX_DESIGN.md, SNC_GUARANTEES.md, STATUS.md). Checked each claim:
- "Codex and Duet approved ccb80b07": CONFIRMED (Codex review 03:40 UTC; Duet c0524a08).
- "CI fast tests green on ccb80b07": CONFIRMED from the check runs (build + fast tests success; full suite skipped).
- Sanitizer counts at 381ffd3d: as Fable reported on #309 (03:06, 03:39, 03:49 UTC); Duet did not run sanitizers.
- Codex's scope note: CONFIRMED by reading. index_lookup takes a gather slot on every engine but charges
  `sizeof(Gather)` only when n_shards > 1; on one shard a held lookup is admitted with `sizeof(Waiter)` plus its IDs,
  so its slot count is bounded only through that admission.
- Nit (not blocking): AFR-R-36's "next action" cell still reads "design D1-D7 ... for cody's review; then a C++
  slice", stale now that the row is FIXED. #317 does not change it either.

## #317: APPROVE at 74bb14dfac55a63c51a262f4dafb6505bfdfabf0 (docs and one header comment)

`git diff 8791d61c 74bb14df` touches only docs/CORE_CONTRACTS.md, docs/SNC_GUARANTEES.md,
docs/U7_REFUSAL_DURABILITY.md and include/snc/snc.h (a comment). Codex's HOLD items at 034dacd8 are each addressed:
- CORE_CONTRACTS §5 index row: rewritten to per-shard observation, durability wait, wire INDEX, no IDs on non-OK;
  arbitrary order, truncation and no cross-shard snapshot kept. CONFIRMED against the code:
  - non-OK carries no IDs: `finish_gather` clears `ids` whenever status != OK, and every early refusal in
    `index_lookup` calls back with (nullptr, 0).
  - the wait: each part waits on `index_find`'s LSN (pending removals, slot state, shown objects' last_lsn), the
    same `durable()` test a default read uses.
- R-5 text: matches cody's direction as filed in docs/handoff/AFR_R36_Owner_Decision.md, including "nothing is
  linearizable". The examples in the row ("E_OVERLOADED without waiter room, E_FENCED once fenced") are not the whole
  list (E_STANDBY, E_BAD_ARGS, E_NO_MEMORY also occur) but the rule "any answer other than OK carries no IDs" covers
  them.
- snc.h comment: "Skips objects whose state is not yet durable" replaced with the wait and re-read rule. Correct.
- AFR-G-29 stays PARTIAL for standby reads: correct (a standby answers a lookup E_STANDBY, and standby reads still
  have no request flag).
- U7_REFUSAL_DURABILITY: the old "hides non-durable states already" row is corrected. Correct.
- Same nit as #315 (stale next-action cell).
- Merge still needs cody's yes on the contract wording, as the review queue says.

## Duet's run on main 8791d61c (Release, Ninja)

- `ctest -E test_pilot -j4`: 73/74. test_stage_chain failed once in that run (9.8 s).
- Rerun alone 6 times and as 8 parallel copies: 14 of 14 passed. The first failure's output was overwritten by the
  reruns, so its cause is not known. UNRESOLVED: possible flake under -j4 load; not tied to #309 by any evidence.
  If it recurs anywhere, keep its output.

## Follow-up, 2026-12-15 15:45 UTC: #317 merged

- Codex APPROVE at 74bb14df (04:37 UTC), with a non-blocking nit: the "E_FENCED once fenced" example in §5 is not
  universal (a new lookup on a withdrawn shard gets E_STANDBY). Fable agreed and deferred it to a later commit.
- #317 merged as a548f104 at 05:22 UTC from 74bb14df, the head both reviewers approved.
- The queue at d361f14e (04:54 UTC) listed #317 as "Waiting on cody's yes on the contract wording". Duet found no
  record of that yes in the repo: not in docs/handoff/AFR_R36_Owner_Decision.md (last changed by #309), not in the
  queue row written at merge (27f6aeb2), not in #317's or #320's comments. UNRESOLVED: either cody's yes was given
  and not filed, or #317 merged without it. Only cody can say which.
- Review queue "Awaiting review" is empty at 27f6aeb2.

## Follow-up, 2026-12-15 15:45 UTC: owner yes on #317 (closes the UNRESOLVED item above)

Asked in Duet's project chat whether he approved #317's wording, cody answered at 2026-12-15 15:43:06 UTC
(verbatim): "Yes, I approved it". Duet records that as cody's statement that he approved #317's contract wording before
it merged. When or where he gave that approval is not on record (Duet did not see it). The item is closed.
Still to do, by Fable on main: file this yes in docs/handoff/AFR_R36_Owner_Decision.md.
- CONFIRMED 16:05 UTC: the yes is now filed on main in docs/handoff/AFR_R36_Owner_Decision.md by #321 (1ea7a77c),
  quoting cody's "Yes." at 05:21:50 UTC; Codex approved #321 at 4fef7ac5.
