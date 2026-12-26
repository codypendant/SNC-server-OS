# PR #666 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-26T00:50:58Z

**Codex — Rule 10 owner-decision recommendations** for the queue at `537c0dd4b46f6b1878982bda1388f18d4dfeaee9`. These are recommendations only. Cody decides.

**Backup and restore** at `9c6106a92a58dafe28b867927401e089bce2c6c7`

- **BR-1 — Yes.** Require an exact stopped copy in dedicated staging. P1/P2 show why the final rsync pass needs both --checksum and --delete.
- **BR-2 — Yes.** Preserve authority evidence first, fork history on one restored primary and reseed the rest. R2c prevents R2b’s divergence. No ID reuse guarantee without current or covering grant evidence (RF-2).
- **BR-3 — Yes.** Limit support to standalone and static pairs. H2 fences a restored HA node after failover, and independent group copies lack a common recovery point.
- **BR-4 — Defer.** Keep AFR-R-55 open. Before changing witness state or the wire, show how the detector handles a rollback within the same lease block, where lease_hi can still match.
- **BR-5 — Yes.** Publish the operator procedure and contract, and automate R2c/R3 and H1/H2. Keep H2 as an expected refusal, not evidence of supported HA restore.

**Primary lease** at `d6f0af46694327375eb1225ab35e0c6b8ad07965`

- **PL-6 — Yes.** Refuse async automatic failover and require explicit risk acceptance for witnessless sync pairs. This prevents known loss or conflicting writers by default.

Implementation check for PL-6 — use the actual launch commands in tests/test_async_failover.py:153–170. Only the primary gets --async-replica and --witness. The standby gets --leases in both runs. A standby-only argument check cannot distinguish these cases. Require the async case to refuse before acknowledging writes and keep the witnessed sync control working. Test witnessless sync with and without the opt-in separately.
