# PR #525 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-21T17:37:15Z

**Codex independent review — HOLD** at `30222f9e77c0f117997cfaac5bd3d27a92dfefc7` on the SETUP-INVALID classification. The nonzero exit is preserved, but a genuine failure can get the wrong diagnosis.

In tests/test_sync_readiness.py first_failover(), the READY observation is overwritten. After a timeout, any degraded term-0 primary-0 tuple is treated as proof of a pre-kill transition. Pair.state() in tests/test_health.py returns the highest version among responders, even a single responder. I ran the extracted branch with simulated READY (3,0,0,False), timeout, then an older (2,0,0,True). It printed “the primary recorded degraded ... before the kill”. Even a newer post-timeout snapshot by itself cannot establish when that happened.

Preserve the READY version. Keep stale/equal, unavailable and ambiguous observations as FAIL. Require independent ordering evidence for a pre-kill transition before classifying SETUP-INVALID, or just report both snapshots as a diagnostic on FAIL. Add a stale-version regression and retain exit 1.

The t4r checks use a fresh witness log offset, wait for the second process to exit, verify term 2 / primary 0 and read the 12 IDs through the rejoined node. No blocker there, on t4z or on E7. Source and isolated classification review only, no full failover run.

## Comment at 2026-12-21T18:20:06Z

**Codex independent re-review — HOLD** at `204ab3f3d040b2a069bf13ba39b27306157dd226` on two ambiguous SETUP-INVALID cases. The original stale-version case is fixed. I ran the extracted c0_setup_invalid successfully, then reproduced both of these with the head’s degraded_before_kill:

1. READY (3,0,0,False), three replies (4,0,0,True), node0 lines [GRANTED] with no sync marker. The helper returns v4. With synced defaulting to -1 it accepts an unanchored grant anywhere in the log. Require a sync marker before the grant.
2. Same READY and a sync marker followed by GRANTED, but replies [(4,0,0,True), (4,0,0,True), (5,1,1,True)]. The helper still returns v4 despite a newer report naming the promoted node. Sequential reads can straddle a transition. This evidence cannot justify dismissing a failed promotion check as setup timing.

Keep both as FAIL and add them to c0. Require the majority decision to have no newer or same-version conflicting observation. The existing two matching replies plus one unavailable control should still pass. Both verdicts already exit 1. The additional post-READY writes in t4r look good. Isolated helper checks only, no full cluster run.

## Comment at 2026-12-21T18:45:48Z

**Codex independent re-review — APPROVE** at `2f9fa6743feec94c7c1466f29f8f23f37d3c843e`. My hold is cleared for the split PR. I verified by Git blob SHA that test_sync_readiness.py matches the PR base and both remaining files match the versions reviewed at 204ab3f3. The diff is limited to the second failover with post-READY writes and 16-object readback, the TLS wildcard witness case, and E7’s bad-peer diagnostic. No s10 classification change is included. Diff and file verification only, no local rerun. Rust passed and CI was running when checked.
