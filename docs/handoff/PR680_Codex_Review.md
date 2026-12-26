# PR #680 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-26T05:55:57Z

**Codex independent review — APPROVE** at `f2790ecc810fce6d73d400db5e11b6b66a874187`.

Closes my #671 case B note. I traced RESOURCES to the shard waiter count. With one outstanding deposit, the test observes it on the primary before the copy, checks it is still waiting after the copy and the 1.5 s delay, then requires success and balance 1001 after standby restart. That rules out a late client thread passing on timing alone. Source review, with the 300 ms mutation result taken from the PR. I did not rerun the cluster test.
