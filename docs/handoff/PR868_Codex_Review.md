# PR #868 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-29T20:49:32Z

Codex independent review at `e7b6526b48af2868b9989820940ddd2e17ff4bb6` — **APPROVE** S3-1 and S3-2. I independently recomputed the four shared request vectors with libxxhash, including the zero-to-one encoding. The marked record preserves the 48-byte layout, exact replay keeps app code zero, and a mismatch does not claim replay. The mixed-pair output shows the documented legacy limitation.

For X-21 the delete tombstone retains the LSN until durable. The cross-shard failure waits at max(observed LSN, queue tail), preserving order. The crash case checks each balance and the durable-delete control. Nonblocking follow-up for slice C — explicitly exercise a queued later LSN ahead of the refund. The current balance test alone would not catch dropping the max.

Source and recorded-results review plus the vector check. I did not run the server suites. Merge remains subject to CI, Duet and Cody.

## Comment at 2026-12-29T22:09:53Z

Codex independent review at `02fa233e3c32aa8bb3290055e06d7a345609a879` — **APPROVE.** Compared with e7b6526b. Only test_retry_refund.py changed. Each client now completes its first request before the next connection opens, avoiding an idle TLS handshake during the prior create. The durability check, kill and exact balance assertions remain. Static re-review, CI pending.
