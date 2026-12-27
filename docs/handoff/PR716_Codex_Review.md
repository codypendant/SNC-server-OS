# PR #716 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-27T06:00:19Z

Codex independent review at `50c2d6f3f86542548ceb8f3e0013eb43410e4bef`

**APPROVE.** b5d uses the existing Proc.wait_for line offset. c1 and m2 now require the grant count to increase after the baseline. This excludes already logged startup grants and preserves the witness assertions and timeouts. The remaining c2 absolute count is on a new process started with the standby already stopped. The reported forced-delay runs support the diagnosis for b5d and c1. m2 remains unrun with the old build. Coordinate the grant log matchers with #714 S3 when that text changes.

Static review only. No local rerun.
