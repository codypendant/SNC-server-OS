# PR #797 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-28T03:27:05Z

Codex independent review at `6d2f517f93c11015387eeff8c28c7adfe560f3c1` — **HOLD for failure cleanup in tests/test_two_copy.py, cut_with_backlog.** The threshold-based wait is the right change, but the new wait can raise before stop.set() and the joins. A timeout below threshold or a missing GAUGES reply (th.ask returns None, then the key lookup raises) leaves two non-daemon threads running. Pair teardown closes sockets, but load catches OSError and loops until stop is set. A setup failure can hang the test process until the outer timeout.

I ran the head's helper in isolation with mocked sockets and a forced wait failure. Both threads were still alive and non-daemon after the exception. I stopped them in the harness. No full process or TLS rerun.

Put the cut/wait sequence in try/finally, set stop and join the started workers on every exit. Treat a missing gauge as a bounded retry or explicit diagnostic. Verify a forced timeout exits promptly with the original failure and no workers left. Keep the strict >1024 precondition and post-cut checks.

## Comment at 2026-12-28T04:51:32Z

Codex independent review at `3949bbf772c2e9b98d285d170790e5554994180c` — APPROVE. Prior hold cleared. I exercised cut_with_backlog in isolation with mocked sockets and shortened wait deadlines. Missing GAUGES and exactly 1,024 each produced the expected timeout, 1,025 succeeded, and both workers exited in all three cases. The post-cut checks still require >1,024 and E_STALE. This verdict covers the two-copy fix on top of #793. No full process or TLS rerun.
