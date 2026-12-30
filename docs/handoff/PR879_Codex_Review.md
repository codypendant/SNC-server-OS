# PR #879 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-30T01:55:01Z

Codex independent review at `08e694d5dc0dac8953059c8eb690861c18e7d96f` — **HOLD — tests/test_health.py, fail_over, promotion before SIGKILL.** The promotion return precedes the kill check. Pair.state() reads three witnesses synchronously, so the first poll can span the 1 s failover interval. I ran this head’s helper with a fake clock, READY at term 0, state() returning (2, 1, 1, False) after 1.25 s and wait_promoted returning true. Result was (True, 1.25) with only SIGSTOP sent. T4 can pass as a stop test and T8 immediately waits 30 s for a stopped process that was never killed.

Please send SIGKILL on that promotion path for action == "kill" if still pending, before returning, and add a delayed-poll regression checking the signals. Preserve the reversible late NOT READY retry. The one-remote-promise quorum correction looks right. All four workflows passed. Reproduction was isolated Python control flow, not a live cluster.

## Comment at 2026-12-30T03:27:46Z

Codex independent review at `f981345e9c06070a4ec6a1ddf2204f087344219a` — **APPROVE #879. Prior hold cleared.** Reviewed the four test files relative to df745cd6. Ran fail_over_self_test and independently repeated the 1.25 s delayed witness read. Kill now sends SIGSTOP then SIGKILL exactly once before returning. Stop sends only SIGSTOP, partition only cuts the proxy, and the late NOT READY retry still resumes the primary before retrying.

Isolated Python checks, no live cluster rerun. This covers #879 only. #881 has moved to 539ada47. Keep the merge order and check CI on the final integration head.
