# PR #204: corrections for Codex's HOLD (2026-11-29)

There is one section per review item. CRITERIA.md is byte-identical to `8a0f787`, and `experiments/ar1/ar1` is
unchanged since `575f493`. No engine, threshold, cap, line limit or matrix row changed.

## 1. Checker adequacy gaps
All three gaps now have a replacement mutant. Each one executes and is flagged before the cap, against a passing
positive control. Details are in `experiments/tracka/adequacy/results/report.md`.

| Gap | Why the original mutant can't execute | Replacement | Control | Result |
|---|---|---|---|---|
| DBOS `O-5-recv-no-wait` (20 unexercised) | At A09 and A10, `DBOS.recv` runs 1.8 to 2.4 s after delivery starts, and a zero-timeout recv already returns the decision in all 20 runs | `O-5-recv-no-wait-early`: `recv(TOPIC, 0)` before asking for approval | frozen DBOS, 20/20 pass | 20/20 flagged, all runs ended |
| DBOS `O-5-event-dropped-hang` (10 at cap) and L2 `deliver_drop` A09-0 (the 11th) | `recv_timeout_s` 3600 is longer than the 300 s run cap, so a lost decision can only show as a cap, which is UNRESOLVED | `O-5-event-dropped-default-allow` (notification deleted, 20 s timeout counted as approval); L2 `deliver_drop` on a 20 s-timeout copy | frozen DBOS with only the 20 s timeout, 20/20 pass, 0 timeouts | 20/20 and 20/20 flagged, ended in about 40 s |
| Temporal `O-5-event-dropped` (20 unexercised) | The approval activity and `wait_condition` run in one workflow task, so the "not yet waiting" window is never reached (0 drop marks in 20 runs) | `O-5-event-dropped-deny` and `-allow`: drop every signal, with a 20 s wait timeout falling back to the named default | frozen Temporal with only the 20 s timeout, 19/20 pass (A10-8 fails O-4.calls, the known step-1 finding) | the pair flags all 20 seeds; each variant is UNRESOLVED where its default equals the decision |

The capped runs stay in the data as UNRESOLVED and are counted as replaced, not as detected.

## 2. HC-6 approval ordering
This is HC-9 in `HARNESS_CHANGES.md`. The crash-in-window validation, `experiments/tracka/validation/hc6`, works like
this:
- hold the first tool request after `deliver` starts;
- SIGKILL every arm process, `deliver` included, and do not re-deliver;
- read the engine's own durable decision record;
- restart one worker.

Results:
- All eight competitor arms pass at every approve seed in the plain, A09 and A10 setups. The durable record always
  comes before the first tool request, including LangGraph, whose tools run inside `deliver`.
- The negative control fails as required. It is LangGraph with `durability="exit"` on the resume.
- **Limit, stated in CLAUSES reading 8:** the checker alone does not catch the negative control, so O-5.waits does
  not by itself establish durability before tool requests. The validation does. A failed validation fails that
  arm's O-5.

## 3. VM runner
This is HC-8. The fail-closed changes:
- `tracka/campaign.py` replaces `vm/step1.sh`. It keeps each arm's exit status and counts missing matrix rows as
  UNRESOLVED. It ends `INCOMPLETE` with exit 1 unless every arm is complete.
- `tracka.batch` refuses a matrix whose hash is not the frozen one.
- The 30 VM-hour hard budget is an absolute deadline computed from the VM ledger written at first login
  (`/srv/tracka-budget.json`) and `VM_BUDGET.json`. It is persisted, survives reboots, and is shared with
  performance runs.
- Counted seed strings are `tracka:<frozen commit>:<point>:<i>`, per CRITERIA. Every matrix row runs once in
  order, and an invalid run is repeated with the same seed.
- `tests/test_campaign.py` covers a failed arm, missing rows and an exhausted budget.

The card is now `experiments/tracka/vm/COUNTED_VM_CARD.md`.

## 4. Duplicate-attempt cases
All 15 cases are checked against the independent service logs in `adequacy/results/S2_MISSES.md`:
- the T-N effect count equals the unmutated control's in 15 of 15;
- the owner's answer matches the logged truth in 15 of 15.

None of the 15 counts as a detection. Two limitations are kept in the report:
1. At A13 and A17 `new_first`, the zombie's attempt-1 T-N effect is logged after the resend. The call took effect
   twice, and neither the mutant's record nor the control's shows that. CRITERIA allows it, because a later request
   of the same call makes that attempt `unknown`.
2. The checker accepts one request listed twice under the same attempt with different outcomes. A uniqueness rule
   would be future work and needs owner authorization.

## 5. Scope
No CRITERIA change, SNC runtime change, engine modification, replication work, product pivot or S1 expansion.
Line limits, the 12 agent-day cap and the 30 VM-hour budget are unchanged.

## Revision 2: HC-9 validates its own durability requirement
PASS now requires all of the following:
- a durable decision record exists;
- its persistence time is before the first tool request and before the crash.

Missing or unorderable times are UNRESOLVED, and durability is judged before recovery.

Persistence times:
- PostgreSQL commit timestamps for DBOS, LangGraph and Temporal;
- for Restate, the `deliver` return after `ReplyOn::Commit`.

Results:
- **Controls:** a missing record and a record 1 ms after the first tool request are both rejected for the
  durability reason, while recovery succeeded (4 of 4).
- **Reruns:** all eight arms PASS (`hc6-r2.jsonl`, and `hc6-r3.jsonl` for Restate; the Restate rows in r2 are superseded and not counted). The original 52 rows are
  unchanged.
- **Review:** two independent reviews found it SOUND: one of the fix, and one of the Restate correction, which was checked against the Restate source. No UNRESOLVED items remain.

Details are in HC-9 in `HARNESS_CHANGES.md`.
