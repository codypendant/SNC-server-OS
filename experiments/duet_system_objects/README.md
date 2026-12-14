# Duet investigation: public clients can delete runtime-reserved objects

Branch `investigations/duet/system-object-deletion`. Author: Claude Duet
(independent adversarial investigator, per the charter of 2026-12-14).
Evidence only. Nothing here is authorized for production; the two patches in
`poc/` are proofs of concept used as mutation controls.

## 1. Baseline

- Main SHA: `61e5b3d7eb6e82a5f1b2d2733a8c97b330e1eb6b` (#285). The engine
  source (`src include tools rust tests CMakeLists.txt`) is byte-identical to
  `fc2a6f42` (the commit of the original finding): `git diff fc2a6f42 61e5b3d
  -- src include tools rust tests` is empty. #284 and #285 changed docs and
  experiments only.
- The original evidence (findings F1-F8 on `fc2a6f42`) stays untouched on
  `claude/investigation-review-2026-12-14` (head `1f8b1712`). This branch
  re-runs and extends it; it does not rewrite it.

## 2. Summary

| ID | Finding | Label |
|----|---------|-------|
| D1 | A client can `DELETE` a `System.Session` object (type 1). The next resend of an already-applied sequenced mutation runs again (double apply). Survives SIGKILL restart and checkpoint. | **CONFIRMED** (S1) |
| D2 | The session delete replicates (sync) and the double apply happens on the promoted standby after failover. | **CONFIRMED** (S2) |
| D3 | A client can `DELETE` a `System.SlotState` object (type 2) after a slot move. After the destination restarts it no longer proves the arrival and refuses every moved object (`E_MIGRATING`, 11 of 11) while the source answers `E_MOVED`: the slot is unavailable everywhere. Neither `placement backfill` nor moving the slot back repairs it. | **CONFIRMED** (S3) |
| D4 | During a move (stopped at STAGED), a client can delete the source's SEALED slot state. After a source restart the source serves the slot again (phase 0, serving 1) and accepts writes; the move then aborts at its commit gate ("source node 1 serves the slot"). No acknowledged write was lost in this run. Impact: any client can unseal a source and abort a migration. | **CONFIRMED** (S5) for the unseal and abort; write loss **not observed** |
| D5 | The client `INDEX` verb answers lookups on the runtime's reserved indexes (`0x80000001` sessions by `client_id`, `0x80000002` slot states by slot). | **CONFIRMED** (S4) |
| D6 | IDs are minted sequentially, so the session object's ID is predictable without `INDEX`: closing `INDEX` alone does not stop D1. | **CONFIRMED** (S1 `predicted`, and build B) |
| D7 | The other public verbs (CREATE, EXEC, create-near, transfer to a system ID) are refused or harmless on reserved types. | **CONFIRMED** for the cases listed in section 6; not exhaustive (HYPOTHESIS that no other path exists) |

Root cause (source-backed, section 4): `Shard::run_delete` has no type check,
and system types register no delete op, so a client delete of a reserved
object is applied unconditionally and logged as an ordinary `DELETE`.

## 3. Corpus checked first

- `docs/RETRIES.md:20-100` and `docs/CORE_CONTRACTS.md` section 7: the dedup
  record `{client_id, last_seq}` lives in a `System.Session` object in the same
  WAL group as the mutation. `CORE_CONTRACTS.md:313`: "Sessions are system
  objects (`type_id < 256`)". Nothing in the corpus says a client may delete
  one, and nothing records that a client can.
- `docs/SNC_GUARANTEES.md`:
  - AFR-G-21 (at most once while the session is ACTIVE; PARTIAL) and AFR-G-22
    (MUST NOT run a sequenced mutation whose session it cannot prove ACTIVE;
    VIOLATED via TTL, AFR-R-06 KNOWN-VIOLATION, fix is AFR-D-05). D1/D2 are a
    new way to reach the same violation: not by a clock or an outage but by any
    client, at will, in one request. The harness's AFR-R-06 exclusion ("avoids
    clock steps and outages") does not cover it.
  - AFR-G-37 (migration serving proof MS-1..MS-4; HOLDS). D3 and D4 erase the
    local proof that MS-1..MS-4 rely on. The fail-closed design held in the
    sense that no wrong answer was served, but availability is lost (D3) and a
    sealed source unseals (D4).
  - AFR-G-40/41 (authentication, authorization; ABSENT) and the fault model in
    section 1.2: a "buggy client" is covered for safety. D1-D4 need no forged
    peer and no admin port: an ordinary data-port client, buggy or hostile,
    is enough. This is not the AFR-R-21 exclusion.
- `docs/U7_REFUSAL_DURABILITY.md:148` (system types' `refuse` create op),
  `docs/MIGRATION_FAIL_CLOSED.md` (backfill, F2 re-seal), `EVIDENCE.md:405-414`
  (sessions do not move with slots, AFR-R-20 / D-08).

## 4. Source locations (61e5b3d)

- `src/core/shard.cpp:806` `Shard::run_delete(..., bool internal)`: checks
  existence, expected version and the type's `delete_op` if one exists. No
  check of `type_id`; a type with no `delete_op` is deleted unconditionally,
  its index entry erased, a `DELETE` record logged and replicated.
- `src/core/session.cpp`, `src/core/slot_state.cpp`: register only a create op
  whose validate is `refuse` (`E_UNKNOWN_OP`) and an index. No delete op.
- `src/core/shard.cpp:1269-1283` `expire_sessions` deletes sessions through
  the same function with `internal=true`: the flag exists, but client deletes
  pass `internal=false` and nothing tests it for reserved types.
- `src/net/server.cpp:108` INDEX handler: no restriction on the index id.
  `Shard::index_lookup` refuses only unknown indexes (`E_BAD_ARGS`).
- `src/core/shard.cpp:3611` `moves_with_slot(type_id >= 256)`, `:3621`
  `slot_state(slot)` (from the index), `:154` `refuse_unserved`.
- `include/snc/registry.h:79` `kFirstUserTypeId = 256`;
  `src/core/registry.cpp:17` refuses user types below it, so the reserved
  range is enforced at registration but not at the data path.

Suspected invariant violated: *objects of reserved types are written only by
the runtime itself* (implied by CORE_CONTRACTS 7 and the registry's reserved
range; not stated as a guarantee anywhere: that is itself a gap, see section 9).

## 5. How to reproduce

From a checkout of this branch:

```sh
sh experiments/duet_system_objects/run.sh
```

It builds the pinned source four ways in git worktrees under `$OUT`
(default `./duet-sysobj-out`), then runs scenarios S1-S5 on each:

| Variant | Source |
|---------|--------|
| base | 61e5b3d unchanged |
| A | + `poc/0001` (owner-side refusal of client DELETE of reserved types, in `run_delete`) |
| B | + `poc/0002` (refusal of client INDEX on reserved indexes, in the server's INDEX handler) |
| AB | both |

Options: `VARIANTS="base A"`, `JOBS=4`, `OUT=dir`. Each scenario can also be
run alone: `SNC_BUILD=<build dir> SNC_TESTS=<checkout>/tests python3 -I
experiments/duet_system_objects/s1_session_local.py [case]`.

Recorded results: `results/results-<variant>.txt` (one `run.sh` run of
S1-S4 and the earlier single-verdict S5) and `results/s5-<variant>.txt` (S5
with separate `seal` and `loss` verdicts, base/A/B/AB and PR #286).

Every line `RESULT <case>: expected ...; actual ... -> AS EXPECTED|VIOLATION`
is the verdict. `SURFACE` lines (S4) record the answer to each probe.

Scenarios:

- **S1** (`s1_session_local.py`), one node. A sequenced deposit of 100, then
  the resend of the same `(client_id, seq)`. Cases: `control` (no delete),
  `index` (find the session with INDEX, DELETE it, resend), `checkpoint`
  (same, with a checkpoint in between and the log lines shown), `predicted`
  (DELETE the predicted next ID with no INDEX). Each case then SIGKILLs and
  restarts the node and reads the balance again.
- **S2** (`s2_session_failover.py`), primary + sync standby. Delete the
  session on the primary, kill it, promote node 2, resend there.
- **S3** (`s3_slotstate.py`), two groups. Move a slot, then DELETE its slot
  state on both nodes (`attack`) or on the destination only (`attack_dst`),
  restart the destination, read all moved objects; then try two repairs
  (`placement backfill`, moving the slot back).
- **S4** (`s4_surface.py`), one node: the public-surface probe (section 6).
- **S5** (`s5_seal_delete.py`), two groups. Stop a move at STAGED (source
  sealed), DELETE the source's slot state, SIGKILL-restart the source, write
  to the source, finish the move, read both sides.

## 6. Expected versus actual (base, 61e5b3d)

| Case | Expected | Actual |
|------|----------|--------|
| S1.control | 1100, resend replayed | 1100, replayed; 1100 after restart |
| S1.index / checkpoint / predicted | 1100, resend replayed | **1200**, not replayed; 1200 after restart (and after checkpoint: log shows "checkpoint: 2 objects") |
| S2.control | 1000100 after failover, replayed | 1000100, replayed |
| S2.attack | 1000100 | **1000200**, not replayed, on the promoted node 2 |
| S3.control | 11 moved objects OK at destination after restart | OK ×11 |
| S3.attack / attack_dst | OK ×11 | **E_MIGRATING ×11** at destination, E_MOVED ×11 at source; backfill: "NOTHING"; move back: stuck ("source EXPORT: NO E_MIGRATING after 60 s") |
| S5.control | source re-seals after restart, write refused, move DONE | phase 2, E_MIGRATING, DONE, destination 1000000 |
| S5.attack | source stays sealed; no acknowledged write lost | `seal` **VIOLATION**, `loss` AS EXPECTED: source phase 0 serving 1, deposit 777 **OK**, move ABORTED at the commit gate, source holds 1000777, destination E_MOVED. No write lost; the seal and the move are gone |

S4 public-surface probe (base):

| Probe | Answer |
|-------|--------|
| INDEX 0x80000001 (sessions) by client_id | OK, returns the session ID |
| INDEX 0x80000002 (slot states) | OK (0 ids on an unclustered node; ids on a clustered one, used by S3) |
| INDEX 0x80000003 (unknown) | E_BAD_ARGS |
| CREATE type 1 / 2, no args | E_UNKNOWN_OP |
| CREATE type 1 / 2, 48-byte args | E_BAD_ARGS |
| CREATE sequenced, create-near | E_UNKNOWN_OP |
| EXEC op 1/2 on a session | E_UNKNOWN_OP |
| EXEC an Account op on a session | E_TYPE_MISMATCH |
| create-near an Account next to a session | OK (ordinary placement hint; no effect on the session) |
| TRANSFER 50 to the session's ID | OK; the credit bounces (type check in `account.cpp`) and the debit is refunded: balance unchanged |
| DELETE session with a wrong expected version | E_VERSION_CONFLICT |
| DELETE session | **OK** |
| DELETE an ordinary zero-balance Account (negative control) | OK |
| Session after SIGKILL restart | E_NOT_FOUND (the delete is durable) |

## 7. Controls

- **Positive controls**: each scenario's `control` case runs the same steps
  without the delete and must be AS EXPECTED on every variant. It shows the
  harness can see a correct replay, a correct failover and a correct move.
- **Negative control**: S4 deletes an ordinary Account on every variant; it
  must stay OK on A and AB, showing the guard does not block normal deletes.
- **Mutation (patched) controls**:
  - A (delete guard only): S1-S3 and S5 (both its `seal` and `loss`
    verdicts) all AS EXPECTED; every reserved DELETE
    answers `E_TYPE_MISMATCH`; the session survives restart. INDEX still
    answers. So the owner-side guard is sufficient for these repros.
  - B (INDEX guard only): every attack still reproduces: S1 by the predicted
    ID (1200), S2, S3 and S5 by the neighbour sweep below. So the INDEX guard
    is not sufficient.
  - AB: both closed; same verdicts as A, and INDEX answers E_BAD_ARGS.
- **Test suite on AB**: `ctest` on the full AB build: 68 of 71 passed
  (`results/ctest-AB.log`). `test_lease_witness` and `test_fail_closed`
  failed while `run.sh` loaded the same 4 cores, then passed when rerun alone,
  on AB and on unpatched base (`results/ctest-rerun-AB.log`,
  `results/ctest-rerun-base.log`). `test_pilot` fails the same way on base: it
  needs full git history (`runner_commit ... is not a commit` in a shallow
  clone). So no failure is attributable to the patches.
- **Finding objects without INDEX**: when INDEX is refused, S2, S3 and S5
  fall back to a neighbour sweep (`duetlib.system_sweep`, the method of PR
  #286's own test): a sequenced create per shard mints a fresh ID, and every
  ID within ±64 of it that answers an Account op with `E_TYPE_MISMATCH` is a
  system object; all are deleted. On build B (INDEX guard only) this still
  reproduces S2, S3 and S5, so for those scenarios too the INDEX guard alone
  is not a fix.
- Restart/WAL recovery is exercised in every scenario (SIGKILL + restart);
  checkpoint recovery in S1 `checkpoint`; replication in S2; migration in S3
  and S5.

## 8. Corrective direction (proposal, for Fable and Cody)

1. Refuse a client `DELETE` of any object whose `type_id < kFirstUserTypeId`
   at the owner, in `Shard::run_delete` when `!internal` (poc/0001). Putting
   it at the owner covers forwarded deletes and the embedded API, not just
   the client port. The status code (`E_TYPE_MISMATCH` in the PoC) should be
   chosen against the status taxonomy; that choice is Fable's and Cody's.
2. As defence in depth, refuse client `INDEX` on reserved indexes (poc/0002).
   On its own it is not a fix (D6).
3. State the invariant as a guarantee ("objects of reserved types are written
   only by the runtime") with a test, and add a regression test per scenario.
4. Consider whether `refuse_unserved`'s serving cache should be recomputed
   when a slot state is removed by any path, so a missing proof fails closed
   at once rather than only after restart (S3 showed serving=1 with the proof
   missing until restart). Judgement, not tested.
5. The Rust core was not examined for this; whether it has the same reserved
   range and delete path is UNRESOLVED.

## 8b. PR #286 (Fable's fix) checked against these scenarios

PR #286 (head `84ce492`) implements both guards (delete at the owner with
`E_UNKNOWN_OP`; INDEX refusal inside `Shard::index_lookup`). All five
scenarios pass on it, including S2 and S5, which its own test does not cover.
Verdict and details: `REVIEW_PR286.md`; raw output
`results/results-pr286-84ce492.txt`.

## 9. Limits

- Every run was on loopback, one machine, 4 cores; no network faults, no
  power-loss simulation (no dm-log-writes), no sanitizer builds.
- Run counts: S1-S4 on base: each case ran at least twice in final form (by
  hand and by `run.sh`) and 3-4 times in earlier forms; S3 attack reproduced
  4 of 4 on `fc2a6f42` and every time since. S5 ran twice on base and once on
  A. None of the results depended on timing in the runs seen: the scenarios
  wait for explicit states (move phases, durable acknowledgements), not for
  sleeps, except S3's 60 s wait for the move back, which is a give-up bound.
- S2 used synchronous replication only; async was not tested.
- D7 is the list of probes run, not a proof that no other path exists.
- No root and no special kernel feature was needed.
- The Rust core was not tested (section 8 item 5).

## 10. Environment manifest

| Item | Version |
|------|---------|
| OS | Ubuntu 24.04.5 LTS, kernel 6.18.44 (x86_64, 4 cores) |
| Compiler | g++ (Ubuntu 13.3.0-6ubuntu2~24.04.1) 13.3.0 |
| CMake / Ninja | 3.28.3 / 1.11.1 |
| Python | 3.13.18 (scripts use only the standard library and `tests/test_fail_closed.py`) |
| Packages | liburing-dev 2.5-1build1, libxxhash-dev 0.8.2-2build1, libmimalloc-dev 2.1.2+ds-2 |
| Build | `-G Ninja -DCMAKE_BUILD_TYPE=Release` (-O3 -DNDEBUG plus the project's warnings); targets snc_server snc_ctl snc_witness snc_load |

Raw outputs of the recorded runs are in `results/`.
