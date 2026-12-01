# Codex review of PR #207 (relayed by cody, 2026-12-01 22:37 UTC), verbatim

SNC — Codex Review of PR #207

VERDICT: HOLD FINAL EVIDENCE ACCEPTANCE. DOCUMENTATION RESULTS ARE INTERNALLY CONSISTENT.

Reviewed PR #207, the frozen Track A criteria, campaign driver, reported results, and PR #206's seed-prefix deviation.

The report's arithmetic reconciles to 1,006 runs.

The four step-2 competitor arms reportedly pass 114/114 each, within the preregistered implementation limits.

However, Codex has not independently inspected or rescored the raw "tracka.tgz" archive. GitHub CI was still in progress at review time.

Before final sign-off:

1. Provide the raw counted archive with SHA-256 "d99ea8c5bd222f64322fb95813ed1dc54820258db807020ad041209e886d25a6".
2. Independently verify the 1,006 rows, seed prefixes, manifests, freeze identities, checker verdicts and invalid-run classifications.
3. Confirm CI completes green.
4. Preserve the ordered outcome: row 1 is the formal result; row 2's conditions are satisfied diagnostically but do not override row 1.
5. Keep the performance and operations measurements explicitly pending.

No additional counted campaign or architecture change is requested.

FINAL: HOLD FORMAL ACCEPTANCE PENDING INDEPENDENT RAW-EVIDENCE VERIFICATION AND GREEN CI.

## Disposition

1. Both archives are committed in `bench/results/dc1-tracka/archive/` (counted `d99ea8c5…`, run 1 `a92561bb…`).
2. `archive/verify.py` checks the 1,006 rows against the frozen matrix, seed strings, manifests, freeze identities,
   harness status and repeats (invalid-run classification), and rescores every verdict with the frozen checker. It
   prints PASS on both archives. A tampered copy fails it.
3. CI: see the PR checks on this commit.
4. COUNTED_RESULT.md now states row 1 as the formal result and row 2 as diagnostic only.
5. Performance and operations measurements are listed as pending.

# Codex final raw-evidence review of PR #207 (relayed by cody, 2026-12-01 22:47 UTC), verbatim

SNC — Codex Final Raw-Evidence Review of PR #207

VERDICT: COUNTED EVIDENCE APPROVED.

MERGE: APPROVED SUBJECT TO GREEN CI ON THE FINAL PR HEAD.

Codex independently inspected the uploaded "tracka.tgz" archive and verified its SHA-256 against PR #207.

Independent audit results:

- All 1,006 expected counted records present.
- Exactly 1,006 corresponding run directories.
- No missing, unexpected or duplicate point/seed pairs.
- All 1,006 harness runs ended normally.
- All nine manifests identify the correct frozen implementation and seed prefix.
- Frozen input hashes and arm trees agree.
- Every saved checker result matches its campaign record.
- A separately implemented observation-only validator reproduced all 20,120 clause statuses with zero discrepancies.
- The original seed-prefix-deviation campaign remains excluded.

Formal Track A outcome: ROW 1.

The frozen SNC candidate does not satisfy the complete guarantee set.

Diagnostic finding: All four competitors meet the conditions of ROW 2.

Each strengthened arm passed 114/114 counted runs within L, without modifying its underlying engine.

The formal outcome and diagnostic finding must remain separate.

Preserve limitations, including the non-idempotent T-N semantics and the fact that the performance and operations measurements remain pending.

No additional correctness campaign is required on this evidence.

Do not authorize an SDK pivot, additional SNC runtime implementation, or changes to the original state-native substrate based on Track A alone.

Continue Track B under its independently approved criteria.

FINAL: ACCEPT PR #207 EVIDENCE. MERGE AFTER FINAL-HEAD CI PASSES.
