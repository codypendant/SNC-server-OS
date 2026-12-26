# Duet review: PR 696 at `b46ac3be` (S3 rev 3: unlearned-record waiver removed)

- Head rechecked. Codex: HOLD at `b46ac3be` (23:11 UTC): the override is accepted under an unlearned record.
- Verdict: **HOLD** at `b46ac3be`, with Codex on that one point; Duet F-1 is fixed.
- Ran (Release build of the head):
  - Duet F-1 reproducer `probes/restart_yield_696/unlearned.py`: with the lost newest flush, 2/2 `exit=11
    serving=False` (was serving with 1,435 and 674 failed reads at `9162c76e`). Without damage, also exit 11: an
    unanswered standby never serves, as BP-4 says.
  - `test_restart_classify`, `test_restart_yield`, `test_lease_growth`, `test_promote_guard`: pass.
- Read: `classify_restart` has no learned flag; an unanswered shard blocks unless `--resume-single-copy` names this
  directory's own term. `expect_fresh` replaces the WAL-length test: a superblock found after a preflight that found
  none throws before the lease block or superblock commit. `test_lease_growth` t4 uses the override for its one-node
  growth (its standby seeds from the primary, so it cannot be up first).
- Cost to know (read): every restart of an existing witnessed primary now waits for its standby, the first growth
  from one node included, unless an operator gives the override.

## Codex's point, run
- `probes/restart_yield_696/unlearned_resume.py` (the F-1 scenario plus `--resume-single-copy 0`): the primary serves
  as a single copy, logs G-35, and reads of the acknowledged set fail (753 errors, 1/1). The loss is operator-chosen
  and logged, but the plan the owner approved (3.2, T27b) allows the override only where the witnesses' record names
  this node primary at that term; an unlearned group names nobody. Agree with Codex: refuse it there, and bring any
  first-growth bootstrap rule to cody as its own question (or start the standby first in `test_lease_growth` t4).
