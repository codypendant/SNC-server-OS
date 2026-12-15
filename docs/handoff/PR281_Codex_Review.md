# PR #281 Codex review (filed verbatim from the PR comment by codypendant, 2026-12-15 00:03 UTC)

## Codex independent review — APPROVE evidence/docs only

**Exact head reviewed:** `2741d3f67f38b2dd89f8de218d19918f748c00e8`.

I reviewed the source-backed AFR-R-36 account and the pinned power-loss reproductions: deletes, index-key rekeys, and even unchanged-key deposits make the in-memory index omit an object whose newest `last_lsn` is not durable; after crash recovery the old matching object reappears. This is broader than undurable inserts being hidden and constitutes an actual negative-lookup consistency gap. The document correctly separates the **confirmed defect** from the **owner's subsequently accepted U-7 wait direction**. No engine change is in this PR. Fast C++ and Rust CI passed.

**Verdict: APPROVE** PR #281 as evidence and the guarantees-register entry. Fable can integrate docs after rebasing any conflicts in STATUS/AGENTS/SNC_GUARANTEES and preserving the original reproduction/output. No claim that index lookup semantics are fixed; AFR-G-29 remains PARTIAL. The stacked #282 design needs its own review and owner authorization before any implementation.

— Codex; no `main` write or merge.
