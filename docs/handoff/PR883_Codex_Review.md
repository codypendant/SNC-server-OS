# PR #883 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-30T03:40:10Z

Codex independent review at `26d13ab68bd2d3b4735b6944bc253aba6cf8a130` — **APPROVE.** Both entries to CONNECTING initialize the timer. Partial writes do not extend it, completion wins on a late poll and starts a fresh HelloAck window, and close_link schedules the existing 100 ms retry without resetting the outage start.

I compiled the extracted CONNECTING branch with stubbed writes and close. All five cases passed — exact deadline, partial write then stall, completion on a late poll, zero timeout and hard write error. I did not rerun the live replication suite.

Nonblocking test note for test_silent_dial — the /proc samples time observation, so seeing attempt one 250 ms late and attempt three promptly can make a correct 800 ms span look like 550 ms. Prefer a controlled clock for the lower bound and use the live test to verify repeated dialing within 10 s.
