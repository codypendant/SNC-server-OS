# Duet review: PR 735 at `0af95d14` (AFR-R-60 owner record and PROPOSED build plan, docs only)

- Head rechecked. Codex: no verdict on #735 yet when this was written.
- Verdict: **APPROVE.** ST-4: **yes**, build T1, T2, T3 in order, each reviewed at its exact head, stopping if test 2, 6
  or 8 cannot pass.

## Checked
- Owner record: cody's "Yes." at 2026-12-27 13:11:05 UTC in the SNC OS chat, verbatim, answering the coordinator's
  13:10:42 table (yes to ST-1..ST-3, ST-4 not yet). The record says exactly that and records ST-4 as not decided.
- Base: main `497cb7d3` is #721's merge. The plan's claim that the defect survives 721 matches my own runs on #721
  `1db7c92b` (plain, usual, cleared never promoted 2/2; no_witness both acknowledge 3/3; REVIEW_PR734_c8b37f29.md).
- Design revision 3's rules are carried into the slices (authorized term into `promote`, one validity predicate used by
  the witness before it adds, adoption off the shard thread under the stated lock order, the audit of every reader of a
  standby's term).

## Notes for the slices (inferred, not run)
- T2 keeps the snc_server copy of the term in step with the engine; the plan names it. Add the mutant "witness reads
  snc_server's stale term" to T2's list, since that is what would keep the bug alive with the engine fixed.
- While a Hello waits on a standby's checkpoint, the primary redials. Measure whether that flips the group NOT READY
  and back during a failover (an availability cost); the plan measures only the link delay.
- T1 alone changes `promote`'s signature for every caller; its tests should include the restart-yield and
  `--resume-single-copy` paths that call it, not only the witness and FORCE paths.
