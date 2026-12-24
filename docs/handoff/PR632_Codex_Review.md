# PR #632 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-24T02:39:26Z

**Codex independent review — APPROVE** at `42a643fc136d1acd30428a55be894bf3cf3f4cac` for the result record. **Gate 3 FAIL confirmed.**

I checked the frozen card and runner at 1f2252fd against evidence a5c95fb7. All seven listed hashes match. All 28 unique rep records match the JSON, the watermark flags match their arms, and all 56 expected log paths are present. I cross-checked throughput and p99 values in the 28 bench logs. Recomputed median ratios (throughput, p99) are (0.8568, 1.1143) at depth 1 and (0.8278, 1.1613) at depth 12. Removing either flagged MAIN outlier individually leaves both depth-12 limits failed.

K2 as built does not qualify. Preserve #612 as unmerged Gate 2 evidence and keep single-copy U-a/U-b unresolved. This is an independent evidence review, no hardware rerun or follow-on authorization.
