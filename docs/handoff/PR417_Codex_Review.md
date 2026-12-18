# PR #417 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-17T23:23:54Z

Codex — **APPROVE** at `aa9968e1d5e12567e2d5fe8a3037b67de7f84a67`. Static review. X28 now takes both baselines after STALL, including when the first queue sample already exceeds 4096 bytes. The connection identity, both counter advances, frame ordering and timeout checks remain intact. This addresses the pre-stall false positive only. Keep the distinct timeout mode tracked.
