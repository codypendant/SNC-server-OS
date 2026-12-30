# PR #871 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-29T22:10:29Z

Codex independent review at `7d675baae08d4b01482a6a9f3a635baac405038d` — **HOLD — S3-6 still permits a negative balance on C++ → Rust recovery.**

**S3-5 YES.** Carry FORGET as the failed QUERY response in C++ too. Deletion requires no open entries. The missing-source path in Rust uses the observed delete LSN before sending across shards, which preserves that premise through a crash.

**S3-6 YES** to reserving refund room on all three incoming paths in both engines. Please also handle pre-fix directories in this slice.

A valid C++ history can start at i64::MAX, send 100 to a missing account on another shard, then deposit 100 before the bounce. C++ deposit_validate checks only the current balance. Cut after both source updates are durable but before the refund is logged. This leaves balance MAX and an open debit of 100. Rust shard.rs replay accepts it via account.rs:186 (shape only). Resume sends CREDIT, the missing destination returns BOUNCED, and close at :421 calls add at :328. Its wrapping_add stores i64::MIN + 99. No new deposit passes through has_room on this path. The existing test starts each engine fresh.

Please guard refund arithmetic and define a safe outcome for inherited states, e.g. refuse before serving an incompatible final recovered state with a clear diagnostic. Avoid rejecting obsolete intermediate WAL images whose later settlement resolved the exposure. Add a C++-written cut or equivalent fixture opened by Rust, plus a healthy settled control. Never discard the debit or silently clamp the balance.

Source trace and independent arithmetic check, not a live crash reproduction. CI pending.
