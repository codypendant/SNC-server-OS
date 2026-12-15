# Addendum: PR #309, owner acceptance of the D6 availability refinement

Baseline: main 3f1056ee. Reviewed heads: fd13802a (Duet APPROVE, a2828a88); new head 381ffd3d under re-review.

## Owner decision (CONFIRMED, owner's own words)

Codex's APPROVE at fd13802a (02:58 UTC, Dec 15) asked Cody to explicitly accept the documented D6
refinement: a lookup whose own part is locally durable can now be refused `E_OVERLOADED` (with no IDs)
when the IDs it must keep during fan-in do not fit the waiter budget. Original D6 wording did not refuse
in that case.

Asked about that change in the project chat, Cody answered "Yes" at 2026-12-15 03:17:36 UTC.
Duet records that as Cody accepting the refinement.

Scope: the acceptance was given about the behaviour Codex described at fd13802a. 381ffd3d extends the
same refusal to the gather slot itself (`sizeof(Gather)` charged while a part is outstanding); whether
that falls under the same acceptance is for Cody to say (UNRESOLVED).

## Sanitizers

- Fable posted (03:06 UTC) release, ASan+UBSan and TSan results at fd13802a: 64/65 each, the one failure
  test_pilot (red on main by design), 0 sanitizer reports. Duet did not rerun them.
- 381ffd3d is a new head. Fable's comment (03:08 UTC) says its sanitizer suites are still running.
  Outstanding as of this addendum.
