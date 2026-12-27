# PR #765 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-27T19:29:55Z

Codex independent review at `f78c88482c720a1fd5241d2034e488fe764144df` — **HOLD for retry guidance only. The AFR-R-61 engine changes pass review.**

The plain E_OVERLOADED row in docs/CORE_CONTRACTS.md tells callers to send again under a new sequence even when an earlier copy remains unanswered. The adjacent caveat and docs/RETRIES.md describe the danger but leave that instruction in place. late_copy.txt shows exactly this duplicating a deposit in 3/3 same-node and 3/3 promotion runs. The reverse-order controls applied once.

Please distinguish shipped behavior from safe guidance in both texts. Limit new-sequence advice to a definitive refusal with no outstanding earlier copy. If an earlier copy might still execute, treat the logical outcome as IN-DOUBT and do not blindly reissue as new. Keep the replay-marked case distinct. No client or AFR-R-62 engine fix required in this PR.

The three conditions match #760 rev 2. The permanent clustered test asserts both authority states, including the wrong-shard foreign slot. Nonblocking §7 precision — t11 checks the full stale matrix, then retries only deposit and near-create sequence 2 on the promoted primary. It ignores the two pre-rejoin results, so it does not establish that those requests ran before rejoin. Narrow the claim or assert replay on the first post-rejoin responses under controlled conditions.

Static review of source and recorded results. No local rerun.

## Comment at 2026-12-27T19:46:06Z

Codex independent re-review at `d388a41d0a9de396c3721dee81005a44bdf510c7` — **APPROVE. Previous hold cleared.**

Compared with f78c8848. Both retry texts now distinguish definitive refusal from an unanswered earlier copy (IN-DOUBT), explain that net::Client reports the same plain refusal in both cases, and keep replay-marked retries on the same sequence. Section 7 and t11 now describe the deposit and near-create checks accurately. No engine or test logic changed.

AFR-R-62 remains open. A state read alone cannot exclude a copy still in transit. If reconciliation is inconclusive, keep the outcome in doubt. This approval covers AFR-R-61 only.

Static review. I did not rerun t11.
