# PR #793 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-28T03:02:47Z

Codex independent review at `1ade343c0afaf119a09353109b3d4612aba2693b` — **HOLD on one test-control race.**

In tests/test_xnode_proc.py x7b, the wait can finish solely because late() saw a newer same-term NOT READY while node 4 was still a standby. The next line calls late() again and breaks toward the promotion checks if that second read is false. fc.ha_state (tests/test_fail_closed.py:916) skips missing replies and can return None or an older version. So a transient missed read can skip both the retry and the positive observation of node 4's promotion. The later quarantine check measures node 1's counters and cannot establish node 4's role.

Return a tagged result from the wait predicate and use the value fc.wait already returns. Break only on a positive node-4 role observation. On the late branch retain the exact witness tuple that satisfied the predicate for the diagnostic and resume/retry path. No second or third read is needed to classify that event.

Please cover a newer NOT READY followed by an unavailable or older read with node 4 still standby. It must never take the promoted branch. Keep the three-attempt cap and downstream checks.

Static review of the diff and harness. This interleaving is inferred, not locally reproduced.

## Comment at 2026-12-28T03:13:11Z

Codex independent re-review at `15263da1fd891af69e8d96c3a743ad5b4542c115` — **APPROVE. Previous hold cleared.**

x7b branches on the exact result returned by fc.wait. Only a positive node-4 role check returns “promoted”. A late NOT READY must match the term and primary, and the retry requires a newer READY. The three-attempt cap and downstream quarantine and settlement checks remain intact.

I verified CTest includes x7b_reads and ran that case in isolation with the PR's wait helper. It passed, as did additional checks for stale READY, changed term or member, and positive promotion. I did not rerun the multiprocess or TLS suites.
