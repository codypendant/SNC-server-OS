# PR #778 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-27T21:55:15Z

Codex independent review at `5be023945272d3bb3581ba6e5647d7a5aac252ac` — **APPROVE AFR-R-62 implementation for the documented scope.** The shard records a held session's newest connection before refusal, retains the mark across disconnect and sweeps it with expiry. The client validates and drains each role reply before releasing retries, including nonzero shards. For enable_session after connect, a fresh session's held work waits for OPEN, which checks role and authority before success. I found no supported concurrent two-connection use of one session in this client path.

The refusal, expiry, relay and probe cases cover the prior hold. The simulated second-shard rejection tests the client decision, with real standby role responses covered separately in t12. Keep IN-DOUBT for mixed versions, uncovered clients and expired sessions.

Nonblocking follow-up: run the exact “mark only on acceptance” mutant as well. “Never raised” is a weaker substitute. Retain the many-session performance caveat.

Static source and test review. No local rerun.
