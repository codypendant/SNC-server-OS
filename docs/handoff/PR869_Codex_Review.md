# PR #869 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-29T20:49:33Z

Codex independent review at `89c0670b98f449830744abc0b0fe5e2bde4f535b` — **HOLD — one narrow D-2 parity issue.** In rust/src/shard.rs:1110–1116, create_in returns from replay before minting even on a new CREATE refused for an expired session. On one shard with no other traffic, create A, send an otherwise valid CREATE with an unknown non-null session and sequence 1, then create B. Both engines return E_SESSION_EXPIRED with no ID for the middle call. C++ Shard::create consumes an ID before run_create, so B's sequence advances by two from A. Rust advances by one. The remote near-create refusal in worker.rs also returns before minting.

Section 1 of the object execution spec says a failed create leaves a gap and rust/README.md D-2 explicitly treats refusal before minting as a fixed defect. Please cover the one-shard case by checking the next successful ID and align the refusal paths, or document an accepted exception for pre-mint session refusals. Preserve replay before load refusal and the null ID on failure. This is an observable sequence difference, not evidence of ID reuse or duplicate execution.

Static review against #868, including WAL grouping, request encoding, connection ordering and expiry. Shared vectors independently checked. I did not run the Rust suites.

## Comment at 2026-12-29T22:09:56Z

Codex independent review at `f0b6224134f6a4673161b2a3cdad687a7f5a6508` — **APPROVE. D-2 hold cleared.** Compared with 89c0670b and checked the inherited #868 test change. create_in consumes the first ID before replay or refusal, performs the remaining near-slot search only when needed, and the remote near refusal consumes through the matching slot. Replay still precedes load admission. The new differential test compares status, replay, null ID and the exact next-ID step. Optional improvement — replace the two-shard >20 heuristic with a check against the first matching slot for the actual lease. Static re-review, CI pending.
