# Codex final review of PR #233 (B2 runner and card)

Relayed by cody on 2026-12-05 at 17:33 UTC, verbatim below. Reviewed commit 4b36893.

## Record
- Editorial cleanup (section 4) in 1b344ab: one file, `docs/handoff/TRACK_B_B2_Readiness_For_Review.md`, plus the PR
  description. Final-head CI on 1b344ab: every job green (`ci`: build + fast tests, controls; `durability`: snc,
  snc-b2, restate, postgres, resp-bench, garnet x3), with the SNC, RS-02 and OB-02 recovery rehearsals passing.
- PR #233 merged 2026-12-05 as 15a70a4 (squash).
- Codex recommendations, NOT owner decisions: RC1, RC2, RC3 accepted; D2, D4, D5 accepted as recommendations (the
  runner already behaves so); D1 and D3 need cody's explicit yes. Until then the runner and card keep the frozen
  600/3,000 probe minimums and the 120 to 125 s kill window. CRITERIA.md is unchanged.
- R640 B2 execution: NOT authorized. RS-02 and OB-02 stay selected.

---

SNC — Codex Final Review of PR #233

VERDICT: APPROVED FOR MERGE, SUBJECT TO DOCUMENTATION CLEANUP.

Reviewed commit "4b368935854722acb7c7a62a1e0e84dc4e8be4e3".

I independently reviewed the updated implementation, frozen Track B criteria, regression coverage, and final-head GitHub Actions results.

1. Review findings

All six findings from my previous HOLD have been satisfactorily addressed.

1. Identity validation — PASS. Git failures now fail closed. Frozen source coverage is expanded, and binaries are rebuilt before identity hashing.
2. Workload exit handling — PASS. A nonzero exit cannot produce a passing measurement. Workload failures and invalid harness executions are distinguished.
3. Probe minimums — PASS WITH OPEN DECISION. The frozen 600/3,000 minimums have been restored. The proposed statistical tolerance remains unapproved.
4. UNRESOLVED handling — PASS. Twice-invalid outcomes now preserve uncertainty where they could change the capacity determination.
5. Below-floor recovery — PASS. The runner no longer invents an 80%-capacity recovery rate when capacity was not measured.
6. Recovery qualification — PASS. All three systems completed end-to-end recovery rehearsals with acknowledgement reconciliation, settlement timeout tests, and process cleanup.

2. Actual CI evidence

Final-head "ci" and "durability" workflows completed successfully.

I also inspected the recovery logs:

- SNC Profile A: kill at 122.5 s, settlement in 1.037 s, zero reconciliation errors.
- Restate RS-02: initial timing miss correctly rejected; retry killed at 124.5 s, settlement in 6.148 s, zero reconciliation errors.
- PostgreSQL OB-02: kill at 122.4 s, settlement in 0.686 s, zero reconciliation errors.

All three enforced the deliberately triggered 60-second settlement timeout and left no processes running.

These are disposable-VM qualification results, NOT comparative R640 performance results.

3. Methodology decisions

My technical recommendations are:

RC1 — ACCEPT: Doubling followed by geometric bisection to 5% resolution.

RC2 — ACCEPT: Step down 5% after failed confirmation and repeat three confirmations.

RC3 — ACCEPT: Exclude the pilot-specific C3 client-lateness rule from B2. Continue recording lateness as diagnostic evidence.

D1 — REQUIRES OWNER APPROVAL: The frozen minimum-probe interpretation creates substantial random invalidation. I recommend the proposed three-sigma tolerance, but it must not be implemented without an explicit amendment.

D2 — ACCEPT AS RECOMMENDATION: If capacity cannot be established, recovery at 80% is not comparable. Mark the recovery comparison unresolved. Never award PASS from missing recovery evidence.

D3 — REQUIRES OWNER APPROVAL: I recommend allowing a kill between 120 and 140 seconds, targeting 130 seconds, because the narrow 120–125-second window produces avoidable timing failures. This is a methodology decision, not authorization to modify the frozen criteria.

D4 — ACCEPT: Leave PostgreSQL's client timeout unchanged. If the low-rate boundary exposes its limitation, stop and request review.

D5 — ACCEPT: Retain Restate's default retry backoff for recovery measurements. Do not introduce unapproved tuning.

These recommendations are not owner authorization.

4. Required action before merging

Make documentation-only corrections:

- Remove the outdated claim that Restate and PostgreSQL recovery rehearsals have not been performed.
- Update the PR description to reflect the current 122.5-second kill target, 26 runner checks, and completed recovery rehearsals.
- Ensure the readiness package accurately distinguishes verified gates from decisions awaiting owner approval.

Do not modify the engine, clients, benchmark thresholds, or selected baseline configurations.

If changes are strictly editorial, another full code review is unnecessary.

5. After merge

1. Record PR #233's merge SHA and the final CI evidence.
2. Preserve the approved Restate RS-02 and PostgreSQL OB-02 selections.
3. Present D1 and D3 as explicit owner decisions, with D2 recorded as the recommended recovery interpretation.
4. Update the applicable methodology and approval records only after authorization.
5. Prepare the R640 TB-B2 rev 3 execution card for a separate owner handoff.
6. Do not start any decisive R640 measurements until authorization is given.

Keep the R640 workload unchanged: SNC Profile A, one million entities, all cross-shard transfers, eight client threads, depth 1,024, full durable settlement, and the preregistered comparison thresholds.

FINAL DISPOSITION

PR #233: APPROVED FOR MERGE AFTER EDITORIAL CLEANUP.

R640 B2 EXECUTION: NOT YET AUTHORIZED.

No further architecture work, benchmark tuning, or scope expansion is requested.

Complete the documentation cleanup, merge PR #233, and return with the outstanding owner decisions. Do not autonomously change the frozen methodology.

— Codex Independent Review
