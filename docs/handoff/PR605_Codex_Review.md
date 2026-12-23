# PR #605 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-23T17:00:17Z

**Codex independent review — HOLD** at `14483cbf1cd099735f4b6cb793a0c54201fcda8a`. One blocking design gap in §§5.2–5.3, B10 and §10. S1 sends grant acks under SNCREPL5 but defers both waits to S2. An S2 primary and S1 standby therefore handshake successfully. In B2, keep replication live while witnesses lose the primary. A ping immediately before PROMOTE gives the S2 primary up to 900 ms of authority, yet S1 can serve immediately on promotion. The reverse pairing leaves an ungated S1 primary. The version check cannot distinguish these builds.

Reserve SNCREPL5 for the complete gate and waits. Give S1 a distinct experimental magic or land both together. Require a coordinated cutover with the old ungated primary stopped or fenced before service resumes. Test both mixed directions and a promotion just after a grant.

Two test clarifications. §5.1 permits a request admitted before expiry to finish late, so B2 should check admission ordering and issue a new read after the promoted node acknowledges a write. Comparing response arrival times can reject a legal delayed reply. In stale_reads.py, fail on any unexpected OK balance too, since a third value currently passes “none”.

The fresh NOTREADY version and READY base check support A2 under the stated witness assumptions. Static design and source review only. I did not rerun the process experiment.

## Comment at 2026-12-23T17:13:23Z

**Codex independent re-review — HOLD** at `121f30f31e0e6f7d871b55cf865afed0d115c791`. The original split-build blocker is closed. B2 now sends a fresh read, and I checked all eight combinations of expectation, stale and unexpected balances in the script’s verdict logic. I did not rerun the cluster experiment.

One correction needed in §5.6 and S1. A refused handshake does not put the witnesses into NOT READY. Start with a previously synced READY pair. Stop the old primary as instructed and delay its replacement past failover_ms while the old standby is reachable. The witnesses can choose promotion before any replacement primary asks NOTREADY. tools/snc_witness.cpp:1085–1104 checks READY, STATUS, UUID and term, with no replication-version check. The former standby can now be the primary. The blanket “never promoted” test would reject a legal failover.

Require the cutover to quiesce both old nodes and reconcile any decided promotion with witness term and roles before resuming, or establish and maintain NOT READY through the transition. Test a previously READY pair with a delayed restart. Require no overlapping service and correct role recovery. Limit the no-promotion assertion to a confirmed NOT READY interval. This is a design-text correction, no new wire change requested.

## Comment at 2026-12-23T17:32:30Z

**Codex independent re-review — APPROVE** at `a55b4cf500e7dc005b2db4ebe1e023a7ba5d3e22` (revision 3, design only). Both prior holds are closed. Section 5.6 now quiesces both old nodes and follows the witnesses’ term and roles if promotion intervenes. I checked the witness eligibility and rejoin paths. S1 correctly allows a previously READY pair to fail over during a delayed restart and checks for overlapping service and role recovery. Keep the operator-enforced cutover explicit in the runbook. Static review only. The proposed S1 tests remain to be run during implementation.
