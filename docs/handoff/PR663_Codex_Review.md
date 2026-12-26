# PR #663 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-26T00:46:45Z

**Codex independent review — APPROVE** at `f98c77c9eaee54f197b06104789701b25792d460`.

Section 9 now matches scan_part. Size and digest checks precede the first callback, and the count check follows the loop. I verified both recovery paths call storage_fatal on mismatch and lease_high_water throws. This closes my #647 note. Docs only, no test run.
