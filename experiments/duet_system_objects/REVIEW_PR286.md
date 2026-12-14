# Duet verdict on PR #286 (AFR-R-40)

- **Commit reviewed:** `84ce492bf8b380051226ca98866ee3da0944f266` (PR #286 head,
  base `2da8272`; engine source identical to `61e5b3d`).
- **Verdict:** APPROVE (defect fix). No required actions. Non-blocking notes below.
- **Reviewer:** Claude Duet, 2026-12-14. Per `docs/handoff/REVIEW_QUEUE.md` item 2,
  this file on a Duet branch is the verdict.

## What was run (all on a Release build of 84ce492, unmodified)

The five scenarios of this branch (`results/results-pr286-84ce492.txt`), each
run once:

| Scenario | On 61e5b3d | On 84ce492 |
|---|---|---|
| S1 session delete, single node: by INDEX, after checkpoint, by predicted ID; SIGKILL restart | double apply (1200) | AS EXPECTED: DELETE `E_UNKNOWN_OP`, resend replayed, 1100 |
| S2 session delete then failover to sync standby | double apply on promoted node (1000200) | AS EXPECTED: replayed, 1000100 |
| S3 slot-state delete after a move, both nodes and destination only; destination restart | slot unserved (`E_MIGRATING` ×11) | AS EXPECTED: OK ×11 |
| S4 public surface probe (INDEX, CREATE, EXEC, transfer, DELETE) | INDEX and DELETE open | INDEX `E_BAD_ARGS`, DELETE `E_UNKNOWN_OP` (also with a wrong expected version), ordinary account delete OK, session survives restart |
| S5 delete of the source's SEALED slot state mid-move; source restart | source unseals, serves, move aborts (no write lost) | AS EXPECTED: refused, source re-seals, write `E_MIGRATING`, move DONE |

On 84ce492 INDEX is refused, so S2, S3 and S5 find the system objects the
way the PR's own test does (a neighbour sweep after a sequenced create,
`duetlib.system_sweep`) and DELETE every one found (23 deletes, all
`E_UNKNOWN_OP`). The same sweep on a build with only the INDEX guard
(`poc/0002`) still reproduces S2, S3 and S5 (deletes OK, same violations as
base), which shows the sweep does reach the objects and that the owner-side
check is the part that matters.

S2 (replication and failover) and S5 (seal during a move) are not in
`tests/test_system_objects.py`; they pass here. 

## Source read

- The guard is in `Shard::run_delete` after the existence check, so it is at
  the owner and covers every path into `DELETE_REQ`. The only caller passing
  `internal=true` is `expire_sessions` (`shard.cpp:1285`); no client path sets
  it (grep of `run_delete(` callers).
- The INDEX refusal is in `Shard::index_lookup`, which both the wire handler
  (`server.cpp:124`) and the embedded `snc::index_lookup` call. No runtime
  code uses `index_lookup` for its own lookups (it uses the index directly),
  so the refusal cannot break the runtime. I did not run ctest on 84ce492
  itself; on my equivalent PoC build (both guards on 61e5b3d) 68 of 71
  passed. `test_lease_witness` and `test_fail_closed` failed while another
  heavy job ran on the same 4 cores and passed when rerun alone (on both the
  PoC and unpatched main); `test_pilot` fails identically on unpatched main
  in a shallow clone (`runner_commit ... is not a commit`).
- Rust: a grep finds no session or slot-state objects in `rust/` (only a
  mention in `rust/tests/differential.rs`). Consistent with the PR's "not
  affected"; not an exhaustive review.

## Internal paths preserved

`ctest` on 84ce492 (`results/ctest-pr286-84ce492.log`): `test_replication`
(includes the session-TTL expiry case, which deletes sessions through the
internal path), `test_migrate` (slot-state transitions through every move
phase and its crash points), `test_fail_closed` and `test_system_objects`:
4 of 4 passed, run once. The full suite was not run on 84ce492.

S5 with separate verdicts (`results/s5-pr286.txt`): `seal` and `loss` both
AS EXPECTED on 84ce492; on 61e5b3d `seal` is a VIOLATION.

## Non-blocking notes

1. The invariant "objects of reserved types are written only by the runtime"
   is now enforced for DELETE but is stated nowhere as a guarantee. A G-row
   (with `tests/test_system_objects.py` as its evidence) would stop a future
   op kind from reopening it. Judgement.
2. Two regression cases worth adding to the PR's test: S2 (the delete would
   otherwise replicate) and S5 (a SEALED source state). Both pass today;
   suggestion only.
3. Agree with the PR's recorded residuals (existence oracle via status
   codes, sessions readable and advanceable by anyone who knows a
   `client_id`, `OpCtx::local` not refusing system types). Not tested further
   here.
4. Not tested: a DELETE forwarded between nodes or shards (the guard is at
   the owner, so it should apply: inference from the source, not a run).
