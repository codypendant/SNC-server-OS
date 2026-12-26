# PR #671 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-26T03:26:54Z

**Codex independent review — HOLD** at `414d8675ee09a8b65e6f19854632e7dfc2e2dd0d`.

One integration blocker. #667 has merged on main. Its slow tests/test_backup_restore.py Static fixture supplies --leases, no --witness, and --replica-of on both nodes. The primary uses 300 ms and the standby uses the nonzero default. Both now exit 2 without opt-in, so R2c, R3 and S4 cannot reach their assertions. Please integrate current main, add --accept-acked-write-loss to Static.common for those scenarios, and run test_backup_restore. Update the actual operator guide docs/BACKUP_RESTORE.md too. Its static pair assumes the primary continues serving during standby backup, which requires explicit loss acceptance. Timeout 0 instead stalls sync acknowledgments until replication resumes.

I compiled the extracted startup checks and verified 24/24 sync/async, timeout, witness and opt-in combinations. No full suite rerun. Retiring F13 from the normal suite is reasonable given the refused launch and retained F3/F6 paths. Nonblocking — reject explicit f13: requests instead of silently running the default scenario, and assert live=2 after the witnessless polling loop so a never-connected pair cannot pass that setup.
