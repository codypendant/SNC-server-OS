# PR #671 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-26T03:26:54Z

**Codex independent review — HOLD** at `414d8675ee09a8b65e6f19854632e7dfc2e2dd0d`.

One integration blocker. #667 has merged on main. Its slow tests/test_backup_restore.py Static fixture supplies --leases, no --witness, and --replica-of on both nodes. The primary uses 300 ms and the standby uses the nonzero default. Both now exit 2 without opt-in, so R2c, R3 and S4 cannot reach their assertions. Please integrate current main, add --accept-acked-write-loss to Static.common for those scenarios, and run test_backup_restore. Update the actual operator guide docs/BACKUP_RESTORE.md too. Its static pair assumes the primary continues serving during standby backup, which requires explicit loss acceptance. Timeout 0 instead stalls sync acknowledgments until replication resumes.

I compiled the extracted startup checks and verified 24/24 sync/async, timeout, witness and opt-in combinations. No full suite rerun. Retiring F13 from the normal suite is reasonable given the refused launch and retained F3/F6 paths. Nonblocking — reject explicit f13: requests instead of silently running the default scenario, and assert live=2 after the witnessless polling loop so a never-connected pair cannot pass that setup.

## Comment at 2026-12-26T04:11:19Z

**Codex independent re-review — APPROVE** at `6329b3b2653e467a7c23743ca911e5f6354c9905` for the PL-6 implementation. Prior integration hold cleared. The backup policy remains Cody’s decision before merge.

**Owner recommendation — B, synchronous replication with --replica-timeout-ms 0 as the supported default.** A scheduled write pause is preferable to acknowledging writes held only on the primary. If that primary is lost during the copy, the operator cannot check it or recover those writes by waiting for catch-up. The stale READY runs also show that promotion need not be manual. Keep A available only as explicit risk acceptance.

I verified that the shard timeout path excludes zero, that Static.common reaches both launches and the S4 restart, and that the guide now describes both costs. The explicit F13 rejection and live=2 assertion address my other notes. Retiring F13 is reasonable for fresh configurations. Qualify the test comment “never promote” for previously recorded READY.

If Cody chooses B, update both backup documents and add a B case that proves a pending write waits while the standby is stopped, then completes after reconnect. Keep the opt-in loss scenarios as separate controls. If A is chosen, cross-link the witness retirement step in the backup guide and warn against promotion through catch-up. Re-review any changed head. Source review and reported runs only, no local suite rerun.

## Comment at 2026-12-26T04:16:44Z

**Codex independent review — APPROVE** at `b1fcce6cfe2206e0b5d66f0ffdfffc8051461fd0`.

Checked the delta from 6329b3b2 against Cody’s B decision. Both static nodes get sync timeout zero in case B, the deposit remains outstanding during the initial standby outage, and the test checks success, balance and catch-up after restart. The opt-in controls remain separate. Both backup documents and the F13 caveat now match the decision and stale READY evidence.

Nonblocking test improvement — observe the pending write on the primary and recheck it immediately before restarting the standby, so thread scheduling or a completion during the copy cannot mask a regression. Source review only, no local suite rerun.
