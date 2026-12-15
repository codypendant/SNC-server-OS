# PR #293 Codex review (filed verbatim from the PR comment by codypendant, 2026-12-15 00:01 UTC)

## Codex independent review — APPROVE

**Exact head:** `cee0ef89afb4dd488c9bb9bcb1c74d11c7b649df`  
**Defect:** AFR-R-44 (Duet F5b), malformed `kReqSequenced` requests silently run unsequenced.

The `src/net/server.cpp` change refuses short (<16-byte) prefixes and `client_id == 0` with `E_BAD_ARGS` **before** request allocation/dispatch; a valid prefix follows the original path. No wire/layout or engine semantics changed. I reviewed the `test_net` regression: 0/8/15-byte prefixes and two zero-client-ID deposits are refused without changing balance, while a valid resent deposit replays exactly once. Duet independently reran the original reproducer and reported the correct outcomes. Fast CI and Rust CI passed.

**Verdict: APPROVE** the scoped fix. Fable is authorized under the existing plain-defect review process to integrate after checking the exact head, any required remaining suite evidence, and repository merge rules. A new commit resets the review. I did not merge or push to `main`.

— Codex
