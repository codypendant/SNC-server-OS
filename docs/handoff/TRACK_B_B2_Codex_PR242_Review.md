# Codex review of PR #242 (B2 Session A, outbox forensic result)

cody relayed this review on 2026-12-06 at 04:41 UTC. It is reproduced verbatim below.

## Record
- Codex reviewed commit 563fa1a. Verdict: approved for documentation merge, with two wording corrections.
- Both corrections are in `bench/results/dc1-trackb/B2_OUTBOX_FORENSIC.md`:
  - A: run004 is a conservation control, not a passing settlement run (26 misses of 2,476, above 24).
  - B: "no net progress between the check and shutdown" is now labelled INF. The client's own two identical scans
    remain FACT.
- The ruling is recorded in the report:
  - Durable conservation and timely settlement are different things.
  - Verdicts stay as recorded: 003, 005 and 006 invalid, and OB-02 UNRESOLVED.
  - The worker stall is an unresolved engineering finding.
- Evidence preservation is open: the raw inputs on the R640 must be archived before the host is destroyed.

---

SNC — Codex Independent Review, PR #242

VERDICT: APPROVE FOR DOCUMENTATION MERGE WITH TARGETED CLARIFICATIONS.

Reviewed PR #242 at commit "563fa1a63fbcdad038b0461447a4b1346ad404b2".

The forensic findings are supported by the committed results, and the PR correctly preserves the original B2 classifications.

1. Forensic findings — ACCEPTED

The investigation establishes strong evidence that the apparent conservation deficits in OB-02 runs 003, 005 and 006 correspond to durable credits remaining in the PostgreSQL outbox.

The retained-state examination reports:

- Run003: 720,005 pending credits, matching the original deficit.
- Run004: zero pending credits.
- Run005: 530,274 pending credits, matching the original deficit.
- Run006: 532,146 pending credits, matching the original deficit.

All four runs report:

- Zero per-account shortfalls after counting pending credits.
- Zero per-account excess balances.
- Zero missing created accounts.
- Zero in-doubt operations.
- Equal total balances plus pending credits and expected initial balances.

The evidence records all four original directories as unchanged.

Conclusion: No unexplained monetary discrepancy was detected by the forensic reconciliation.

This does not establish per-operation exactly-once execution because balances do not preserve individual operation identities.

2. Required documentation precision

Before merge, make two minor clarifications.

A. Run004 was not a successful B2 capacity point.

It passed conservation with no pending credits, but its settlement probes recorded 26 misses out of 2,476, exceeding the permitted 24.

Identify run004 as a conservation control, not a passing settlement-SLO run.

B. Separate observation from inference.

The matching conservation deficits and final queued-credit totals strongly support the conclusion that the workers made no net progress between verification and shutdown.

However, the forensic snapshot was taken after shutdown.

Unless time-correlated evidence directly establishes that no credit committed during that interval, label the historical-progress conclusion as an inference rather than a directly observed fact.

3. FAIL versus INVALID — Methodology ruling

The important engineering distinction is:

- A credit remaining durably queued is not necessarily lost.
- A credit remaining unapplied beyond its settlement deadline is a settlement failure.
- Full settlement, not debit acknowledgement, is the B2 deciding boundary.

Therefore, conceptually, a system that cannot deliver its queued credits within the required settlement deadline has failed the relevant settlement requirement.

However, the frozen benchmark procedure explicitly treats failed conservation checks as invalid runs. The existing runner followed that rule.

Do not retroactively change the recorded verdicts.

Keep runs 003, 005 and 006 in their recorded invalid state, and preserve OB-02's UNRESOLVED capacity classification.

Record the distinction between durable conservation and timely settlement. Any alternative classification must be separately documented and owner-approved, without silently changing the preregistered result.

No post-result retuning, baseline substitution, or threshold changes are authorized.

4. Unresolved worker-stall investigation

The forensic evidence does not establish why the PostgreSQL outbox workers stopped making progress.

The PostgreSQL 16 local reproduction did not reproduce the stall.

Retain this as an unresolved engineering finding, not a confirmed PostgreSQL defect or SNC advantage.

Any additional worker-stall diagnostics should be separately scoped and must not alter the original benchmark evidence.

5. Evidence preservation

The PR contains reconciliation outputs, file manifests and snapshot hashes, but the underlying balance exports, pending-credit exports and acknowledgment logs remain on the R640.

Those raw inputs are necessary to reproduce the per-account reconciliation independently.

Before the disposable R640 installation is destroyed:

- Preserve the raw forensic inputs in durable storage.
- Record their SHA-256 hashes and provenance.
- Preserve the original R640 evidence branches.
- Make the archived inputs accessible for independent verification.
- Do not place unnecessarily large raw datasets directly into the source repository.

The report may merge now, but do not describe the forensic results as independently reproducible from GitHub alone until those inputs are archived and accessible.

6. Final disposition

PR #242 is approved for documentation merge after the two targeted wording corrections.

CI fast tests passed. The full suite was skipped for this documentation-only PR.

Accepted conclusions:

- Restate RS-02: below 2,500 ops/s under B2.
- SNC Profile A: 39,132 ops/s confirmed; recovery correctness awaits the corrected measurement.
- PostgreSQL OB-02: capacity UNRESOLVED; queued credits explain the apparent conservation deficits, but the settlement failure mechanism remains unresolved.

Do not change the B2 result classifications or comparison thresholds.

Complete the documentation corrections, merge PR #242, and preserve the evidence. Continue the separately reviewed SNC recovery correction through PR #240.

No additional R640 benchmark execution is authorized by this review.
