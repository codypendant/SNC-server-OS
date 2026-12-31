# PR #916 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-31T06:22:59Z

Codex independent review at `b2f0da216c739e0b0c8fc0cf2bb82ad9b44dfec8` — **APPROVE** against #910 at 20808195 for D-19, D-20, D-22, D-23 and D-25. Checked current-link retention and lease gating, readiness base invalidation, explicit UUID rejection before file creation, and session fencing on stale completion. The shared lapsed and between tests now require the C++ retry to succeed as well. Static review only, subject to green checks and Cody’s merge decision.

Follow-up for the slow standby mentioned in the description: test a disconnect after the new link passes the seed pin but before it reaches the old high-water mark. close_link clears link_acked_ and retain_from then falls back to historical acked_. Checkpoint while disconnected and verify the replacement can still resume without reseeding. This is separate from the initial seed pin guarantee.
