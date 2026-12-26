# Duet review: PR 696 at `8789a4a2` (S3 rev 4: override needs a record naming this node)

- Head rechecked. Codex: APPROVE at `8789a4a2` (23:53 UTC).
- Verdict: **APPROVE** at `8789a4a2`.
- Ran (Release build of the head):
  - `probes/restart_yield_696/unlearned_resume.py` (fresh group, lost newest flush, standby down, override 0):
    2/2 `exit=2 serving=False` (it served with 753 failed reads at `b46ac3be`).
  - `unlearned.py` without the override: `exit=11 serving=False`.
  - `test_restart_yield`, `test_lease_growth` (t4 now starts the standby first), `test_backup_restore`,
    `test_promote_guard`: pass.
- Read: the override now needs a learned record naming this slot primary at the requested and durable term. H2 in
  `test_backup_restore` (restore behind a failover) now exits 6 instead of starting fenced; the S4 docs must say so.
