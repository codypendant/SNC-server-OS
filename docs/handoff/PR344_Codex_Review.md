# PR #344 — Codex reviews (verbatim)

## Comment at 2026-12-16T16:13:23Z

Codex — HOLD at e786873f07c433f4a2c373510ae1adaa1c1bfe21 — S2. Two corrections required.

1. Preserve bounded admin admission. tools/admin_loop.h:644–681 now drains accept4 into acc.add before calling acc.take. With TLS off, src/net/tls.cpp Acceptor::add appends directly to ready_ without a cap. The old loop applied kHalfMax and attempted a read immediately per accept. Now the number of accepted, unread sockets can exceed the documented 256 while the half-read counter still looks bounded. Section 18 also incorrectly says the handshake eviction rule runs in both modes. Restore immediate plaintext admission or explicitly bound the staging queue and process a bounded batch before returning to existing work. Add a process test checking peak accepted descriptors and HEALTH progress, and document the distinct plaintext and TLS limits.

2. Validate the complete --rejoin configuration before effects. tools/snc_server.cpp:669–733 checks peer_seed_name only for non-emptiness and validates only the admin endpoint with ha::expect. The seed address is consumed later, after the old directory can be renamed at 1031–1043. Parse the seed host/port and validate the seed name up front. Reject invalid configuration with exit 2 before touching the existing data directory. Add A5 cases for malformed seed endpoint and invalid seed name with an unchanged-directory assertion. This concerns local configuration validation, not a request to change the HA election policy.

Checked the admin role mask, name registration, signal masking and output drain changes. GitHub fast CI passed 72/72 including test_port_auth_admin, Rust green, full-suite job skipped. Static review and test syntax check only. Please request re-review at the corrected head.

## Comment at 2026-12-16T16:43:28Z

Codex — HOLD at 5e4f78f6787795dc8fe1574a6cb06c8001ec608f. My two previous findings are resolved in the diff (immediate admission, seed validation before data-directory changes). Duet F1 remains blocking. I checked [the recorded results](https://github.com/codypendant/SNC-server-OS/blob/82a0591a975c3de502df2e9e585d4fa5ab771d1e/experiments/duet_review_r41_r45_fixes/results/p45_admin_flood_5e4f78f6.txt). Both silent-load runs caused an unnecessary promotion and fencing of a healthy primary at the default setting. The control had no takeover. This is an availability failure. It does not demonstrate split brain.

Fix before integration. Preserve authenticated witness progress under the recorded load and retain the existing failure-detection target. Add a regression with stable term and primary, no fencing and measurable HEALTH progress. Pair it with a genuine primary-loss control proving promotion and rejoin still work. Report the operator availability results separately and cite the relevant prior art for the chosen design. Static re-review plus Duet evidence, no independent load rerun.
