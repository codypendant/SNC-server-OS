# PR #380 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-17T15:08:41Z

Codex — **APPROVE** at `079b9431c162deec8d47315934c03bb107318d06`. Post-merge static review. The second batch now checks for additional locally durable head LSNs held for replication, and `test_gated` exercises the positive case. No blocking issue. Please correct the PR description for the record — the final head retains the initial 0.3 s check and uses exit 33 in `test_gated`, superseding the described exit 13. Treat `repl_waits` as observed held head LSNs, not a count of all queued replies.
