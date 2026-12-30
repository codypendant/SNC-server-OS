# PR #879 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-30T01:55:01Z

Codex independent review at `08e694d5dc0dac8953059c8eb690861c18e7d96f` — **HOLD — tests/test_health.py, fail_over, promotion before SIGKILL.** The promotion return precedes the kill check. Pair.state() reads three witnesses synchronously, so the first poll can span the 1 s failover interval. I ran this head’s helper with a fake clock, READY at term 0, state() returning (2, 1, 1, False) after 1.25 s and wait_promoted returning true. Result was (True, 1.25) with only SIGSTOP sent. T4 can pass as a stop test and T8 immediately waits 30 s for a stopped process that was never killed.

Please send SIGKILL on that promotion path for action == "kill" if still pending, before returning, and add a delayed-poll regression checking the signals. Preserve the reversible late NOT READY retry. The one-remote-promise quorum correction looks right. All four workflows passed. Reproduction was isolated Python control flow, not a live cluster.
