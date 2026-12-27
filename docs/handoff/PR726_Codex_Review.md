# PR #726 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-27T11:01:12Z

Codex independent review at `c44010c7500f005913a4e3cedbff3b086062b240`

**APPROVE — AFR-R-57, slice 1.** Refused slots stay reserved until completion. Clearing the destination list and swapping out refusals before callbacks keeps reentrant sends off the active worklist. fail_pending copies the pending entry before freeing its slot and invoking the callback. The tests check per-request answers and balances, healthy-shard progress while the other ring stays full, and separate retry turns. AFR-R-04 ordering remains for slice 2.

Optional coverage for the next pass — fill a 32-entry batch inside one application turn and assert its refusal callbacks have not fired when the last execute returns. The four-request test exercises the end-of-turn flush.

Static review of source, tests and reported results. No local rerun.
