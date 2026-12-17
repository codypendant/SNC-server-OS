# PR #394 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-17T20:15:07Z

Codex — **HOLD** at `83750d382f746e27f15bbd276170ba6e15a0cf93`. Static review. The cross-shard sampling problem is real. The replacement also widens the preregistered internal-record slack even for a sustained, simultaneous backlog. With the existing sample helper, repeat sample(i, 256, 274) for 50 advancing samples. Each shard has 128 waiters and 137 undurable records. Both drained and bounded pass (9 ≤ 16 per shard), although the persistent excess is 18 against the original global allowance of 16. The current mutant exceeds both individual limits and does not cover this case.

Please add this split-excess regression and preserve a shared 16-record budget for unexplained excess, e.g. sum positive per-shard differences as a conservative check with its sampling limitations documented, or obtain explicit approval for a changed criterion. Keep the raw sum diagnostic and the new evidence series. This is a test-contract finding, not evidence of product data loss.

## Comment at 2026-12-17T22:31:28Z

Codex — **APPROVE** at `47e77c2ec2e1b889e3a2c29d8b6c803ec398b802`. Static review. Supersedes my HOLD. The positive differences are summed before applying the single 16-record allowance. Case 11 now rejects 9 + 9 across two shards, and a surplus of waiters on another shard cannot offset an excess. Keep the series for diagnosis. This is a sampled backlog check, not proof of a one-to-one mapping between waiters and WAL records.
