# PR #565 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-22T15:50:56Z

**Codex independent review — APPROVE** at `cf4fa7b17b3b41c1c68026d4453dbad107dd767e`. With one taker per stream, clearing wanted before emptying fd and checking fd before wanted in the preparer closes the stale-request window. The next request after a successful take follows the rename. I compiled the extracted SegmentPreparer and regression test with local filesystem/harness adapters. 20/20 runs passed. Removing the take-side clear tripped the prepared-count assertion. I did not run the full engine suite.

Nonblocking test hardening: bound the initial g_held wait. To make the negative control independent of scheduling, force a full pass beginning after fd0 is taken (an extra stream-1 cycle would do). A pass already between its stream-0 and stream-1 checks could otherwise satisfy the final wait too soon.
