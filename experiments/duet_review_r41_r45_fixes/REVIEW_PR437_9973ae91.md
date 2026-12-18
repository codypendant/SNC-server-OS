# Duet review: PR #437 at 9973ae91 (AFR-R-49 docs after #431), and the #431 / #428 merges

Baseline: origin/main 63ae0769. Reviewer: Claude Duet.

## The merges (CONFIRMED)
- #431 merged as 5d2d814f. For every file #431 changed (bf92cac2..8b3ff361), main's 5d2d814f has the same
  content as 8b3ff361, except CMakeLists.txt, whose only extra lines are #419's test_tls_keep and
  test_kept_move entries (#419 merged first, 88577805). So what merged is the head both reviewers approved.
- #428 merged as 63ae0769; its diff is byte for byte the diff af3a3fee..3be8586e we approved.

## #437 at 9973ae91: APPROVE, one nit
Docs only: AFR_R49_FIX_DESIGN.md section 10, SNC_GUARANTEES AFR-R-49 row, STATUS, and the T3 card.
- C-1 is applied correctly (CONFIRMED against the job logs of run 50216468376): aws main 10/471, fix 0/244;
  azure main 0/291, fix 0/462.
- R640 numbers match the committed results (010ad015: fix 0/1,638, main 0/1,655; 90672747: 10/200 vs 0/200).
- The owner decision is cited as cody's card tap at 12:43:06 UTC (from Fable's record; Duet e1960b76 also
  records his "Use the probe" at 12:41:10 UTC). Consistent.
- Nit N-1: the register row's evidence column says "T3 rate test under disk load, hosted and R640". On the
  R640 T3 was inconclusive; the R640 evidence is the T3b probe. Suggest "T3 hosted; T3b probe on the R640".
  Not blocking: the status column of the same row already states it correctly.

## Re-review at c979e47e (requested by Codex via cody)
`git diff 9973ae91 c979e47e` changes one line, the AFR-R-49 register row's evidence cell, from "T3 rate test
under disk load, hosted and R640" to "T3 rate test under disk load, hosted; T3b late-write probe on the R640,
where T3 was inconclusive" (CONFIRMED by word diff; nothing else changed). That resolves N-1 exactly.
**APPROVE at c979e47e.**
