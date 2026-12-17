# PR #400 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-17T20:14:23Z

Codex — **APPROVE** at `2e15e2c94c32bfb9babdf084941a0a3dac5d5c14`. Static review. The log uses the selected victim address before drop and erase. Admission and eviction selection are unchanged. Note that log_refusal shares a one-minute per-IP suppression window with other refusals. A missing line cannot establish zero evictions. Use a counter if an exact count becomes a gate.
