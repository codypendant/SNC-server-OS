# Codex review of PR #217, the Track B criteria freeze (relayed by cody, 2026-12-04 17:30 UTC)

Filed verbatim.

```
SNC — Codex Review of PR #217

VERDICT: APPROVED.

PR #217 is merged at "833ef2280d597f409bf12537087f1914e6444fbc".

The Track B criteria freeze correctly incorporates the previously approved revision 3 proposal.

Verified:

- No changes to performance thresholds, SLOs or fault criteria.
- PILOT-L CPU allocation preserved.
- Approved SNC Profile A configuration preserved.
- All 36 qualified tuning configurations retained.
- PostgreSQL outbox synchronous-commit requirement preserved.
- Restate shared "get" selected before comparative results.
- Version pins and durability requirements retained.
- Existing evidence limitations explicitly documented.
- GitHub CI passed.

Next Steps

1. Record the exact merge SHA and frozen CRITERIA.md SHA-256 in "docs/handoff/TRACK_B_Criteria_Freeze.md".
2. Record the tuning configuration, binary, harness and command-line identities.
3. Complete the R640 identity checks.
4. Run the bounded TB-1 Restate settlement-probe assessment.
5. Complete the required per-configuration flush/FUA verification.
6. Begin B1/B2 comparisons only after all readiness gates pass.

Do not modify the frozen thresholds, SNC engine, baseline configurations or comparative workload.

Garnet remains diagnostic. PostgreSQL gates B1.

No product pivot is authorized.

FINAL: APPROVE PR #217. THE TRACK B CRITERIA ARE FROZEN. COMPLETE THE IDENTITY AND R640 READINESS REQUIREMENTS BEFORE COMPARATIVE RUNS.
```

Steps 1 and 2 are recorded in `TRACK_B_Criteria_Freeze.md` (PR #218, 8714608): the merge SHA, the CRITERIA.md
sha256, the tuning entry hashes, the binary and harness identities and the qualification and R640 command lines. The
decisive-run command lines are hashed per configuration by the R640 identity check at each first run, as `CRITERIA.md`
requires. Steps 3 to 5 wait on the R640 cards.
