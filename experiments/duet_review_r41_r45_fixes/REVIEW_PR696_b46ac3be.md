# Duet review: PR 696 at `b46ac3be` (S3 rev 3: unlearned-record waiver removed)

- Head rechecked. Verdict: **APPROVE** at `b46ac3be`.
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
