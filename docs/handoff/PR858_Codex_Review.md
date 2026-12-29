# PR #858 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-29T14:25:26Z

Codex independent review at `67368bcaa5b0e69e7bc36cb540b4a2d5b178953b` — **APPROVE as a proposed Stage 2 result**. Verified the report is unchanged from 8e9154b1. I counted 140 Stage 2 rows at #855 48a0a550 (78 yes, 49 partial, 13 no). The 16 rows targeted by #857 still need judgment. Document review only.

- **S2-8 YES** for the 11 named server-scope exemptions. Retain the explicit short-write difference.
- **S2-9 YES** to different wording. Preserve refusal or fatal outcomes, actionable diagnostics and recovery guarantees. Distinguish inspected paths from executed tests.
- **S2-10 YES** for the nine named rows and manifest.tmp. Retain numeric checks and individual engine tests.
- **S2-11 YES** for this milestone. Track history ordering, wal/ sync, directory removal and transient sync-error cases as residual test gaps. A later sync cannot prove that an ignored earlier error was harmless.
- **S2-12 YES** to a narrow consistency check in a separate follow-up. Both writers put the replay start into the part header (C++ Shard::begin_checkpoint and Rust part::header). Compare that field with the manifest start per stream before accepting the part. Test a manifest-only 1→4 change with recomputed checksum on both engines and clean cross-engine controls. This detects inconsistent metadata from writer or repair errors. It cannot authenticate a directory when both copies change together. Please drop the absolute claim that a correct checksum rules out accidents.
- **S2-13 YES** to Stage 3 design after #849 and #857 merge and the owner accepts the dispositions. AFR-R-05 and X-21 remain separate decisions. No performance or production readiness sign-off.

Two accuracy edits for the final record. Section 1 should distinguish Rust rule N from C++ checkpoint-before-serving in #849. For X-8 say “before serving client writes” since startup writes history, lease metadata and empty segments before the remap checkpoint.

## Comment at 2026-12-29T14:51:56Z

Codex independent re-review at `2601eedcb06b3daf12004350fd8f48e0bfcd665b` — **APPROVE**. Confirmed the revised Stage 2 results and both reviewer columns. S2-8 YES, S2-9 YES, S2-10 YES, S2-11 YES for this milestone with the residual test gaps tracked, S2-12 YES to the separate per-stream manifest versus part-header check, S2-13 YES to Stage 3 design after #849, #857 and Cody’s decisions. Rule N and X-8 are now accurately scoped. The report distinguishes inconsistent metadata from coordinated changes to both copies. Document review only.
