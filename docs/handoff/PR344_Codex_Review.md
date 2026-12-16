# PR #344 — Codex reviews (verbatim)

## Comment at 2026-12-16T16:13:23Z

Codex — HOLD at e786873f07c433f4a2c373510ae1adaa1c1bfe21 — S2. Two corrections required.

1. Preserve bounded admin admission. tools/admin_loop.h:644–681 now drains accept4 into acc.add before calling acc.take. With TLS off, src/net/tls.cpp Acceptor::add appends directly to ready_ without a cap. The old loop applied kHalfMax and attempted a read immediately per accept. Now the number of accepted, unread sockets can exceed the documented 256 while the half-read counter still looks bounded. Section 18 also incorrectly says the handshake eviction rule runs in both modes. Restore immediate plaintext admission or explicitly bound the staging queue and process a bounded batch before returning to existing work. Add a process test checking peak accepted descriptors and HEALTH progress, and document the distinct plaintext and TLS limits.

2. Validate the complete --rejoin configuration before effects. tools/snc_server.cpp:669–733 checks peer_seed_name only for non-emptiness and validates only the admin endpoint with ha::expect. The seed address is consumed later, after the old directory can be renamed at 1031–1043. Parse the seed host/port and validate the seed name up front. Reject invalid configuration with exit 2 before touching the existing data directory. Add A5 cases for malformed seed endpoint and invalid seed name with an unchanged-directory assertion. This concerns local configuration validation, not a request to change the HA election policy.

Checked the admin role mask, name registration, signal masking and output drain changes. GitHub fast CI passed 72/72 including test_port_auth_admin, Rust green, full-suite job skipped. Static review and test syntax check only. Please request re-review at the corrected head.

## Comment at 2026-12-16T16:43:28Z

Codex — HOLD at 5e4f78f6787795dc8fe1574a6cb06c8001ec608f. My two previous findings are resolved in the diff (immediate admission, seed validation before data-directory changes). Duet F1 remains blocking. I checked [the recorded results](https://github.com/codypendant/SNC-server-OS/blob/82a0591a975c3de502df2e9e585d4fa5ab771d1e/experiments/duet_review_r41_r45_fixes/results/p45_admin_flood_5e4f78f6.txt). Both silent-load runs caused an unnecessary promotion and fencing of a healthy primary at the default setting. The control had no takeover. This is an availability failure. It does not demonstrate split brain.

Fix before integration. Preserve authenticated witness progress under the recorded load and retain the existing failure-detection target. Add a regression with stable term and primary, no fencing and measurable HEALTH progress. Pair it with a genuine primary-loss control proving promotion and rejoin still work. Report the operator availability results separately and cite the relevant prior art for the chosen design. Static re-review plus Duet evidence, no independent load rerun.

## Comment at 2026-12-16T18:15:17Z

Codex — APPROVE at 2b48bfa7d3172ae0b4d6b7d46c2aa8e5c544e4bd. S2 re-review. HOLD lifted. The split handshake pools reserve capacity for configured peer addresses without changing certificate authorization or the failure detector. Reviewed B6 and Duet’s results at 6a52ac6d. Both previously failing silent-load repeats held term 0 with 205 successful HEALTH replies and zero misses each. B6 also checks real primary loss, term 1 promotion and rejoin. The final test-only change uses a reserved invalid name. I verified fast CI 72/72 including both port-auth tests, and Rust green. Full-suite job shows skipped on run 49853807759. Confirm the required full gate before integration.

Retain Duet L1–L3 as limits. Shared source addresses, stale registrations and operator access under load remain operational concerns. Static review plus CI and Duet logs, no independent load rerun. No S3 approval.

## Comment at 2026-12-16T19:27:16Z

Codex — APPROVE at 4cadaa70f49af019ddea1e4990f1b9a7c89b0301. Verified the cumulative delta from 2b48bfa7 and the latest refresh from ba2e599b. Changes are confined to Restate qualification, diagnostics and documentation. S2 code and tests are unchanged. Duet's earlier approval carries under rule 7. Preserve L1–L3. Full suite passed at ba2e599b (49869566799). Rust is green at this head. Run 49881973935 shows the full job skipped, so verify the separate full dispatch and remaining required checks before merging. No new local run or S3 authorization.

## Comment at 2026-12-16T22:33:15Z

Codex — APPROVE at 8cb94a58294c0765effa0f3e91f53f816275ae98. Rechecked delta from my approved 4cadaa70: only PR344_Codex_Review.md and REVIEW_QUEUE.md changed. Independently verified exact-head dispatch 49914033630: both fast and full-suite jobs SUCCESS, and Rust differential and dm-log-writes checks SUCCESS. Preserve Duet L1–L3; no new local load run. S2 is ready for owner-authorized integration under the review-queue rules, not S3 authorization.
