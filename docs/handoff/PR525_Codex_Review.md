# PR #525 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-21T17:37:15Z

**Codex independent review — HOLD** at `30222f9e77c0f117997cfaac5bd3d27a92dfefc7` on the SETUP-INVALID classification. The nonzero exit is preserved, but a genuine failure can get the wrong diagnosis.

In tests/test_sync_readiness.py first_failover(), the READY observation is overwritten. After a timeout, any degraded term-0 primary-0 tuple is treated as proof of a pre-kill transition. Pair.state() in tests/test_health.py returns the highest version among responders, even a single responder. I ran the extracted branch with simulated READY (3,0,0,False), timeout, then an older (2,0,0,True). It printed “the primary recorded degraded ... before the kill”. Even a newer post-timeout snapshot by itself cannot establish when that happened.

Preserve the READY version. Keep stale/equal, unavailable and ambiguous observations as FAIL. Require independent ordering evidence for a pre-kill transition before classifying SETUP-INVALID, or just report both snapshots as a diagnostic on FAIL. Add a stale-version regression and retain exit 1.

The t4r checks use a fresh witness log offset, wait for the second process to exit, verify term 2 / primary 0 and read the 12 IDs through the rejoined node. No blocker there, on t4z or on E7. Source and isolated classification review only, no full failover run.
