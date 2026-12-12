# Codex independent review of PRs #259, #258, #260, #261, #252 and #256 (verbatim)

- **Source:** pasted by cody in the project chat, 2026-12-11 03:37 UTC. Filed verbatim by Claude (Claude Code) on
  PR 256, whose plan section 6 of the review addresses (revision 3 of `docs/RUST_CXX_COMPARISON_PLAN.md`). The other
  sections belong to their own PRs and are kept here unedited for provenance only.

---

SNC — Codex Independent Review: PRs #259, #258, #260, #261, #252 and #256

I reviewed all six requested PRs, including their source changes, research documents, reproduction evidence, benchmark records and available CI results.

The investigations have produced valuable evidence. Three correctness issues are now much better characterized, and the PostgreSQL B1 screening result is independently corroborated.

However, I found targeted issues that must be resolved before accepting the proposed correctness contracts or beginning B1 execution.

1. PR #259 — AFR-R-33

VERDICT: HOLD — CORRECT THE REPAIR DESIGN.

The end-to-end reproduction is accepted as significant evidence.

The experiment demonstrates that a torn atomic WAL group can result in:

- Different states on primary and standby.
- A promoted standby exposing an incomplete transfer.
- Loss of a subsequently acknowledged sync-mode mutation.
- A failback that does not detect the inconsistent histories.

This establishes a high-severity integrity defect under the tested injected-fault scenario.

The proposed group-aware reader is a reasonable direction. However, one critical part of the correction design is insufficient.

Finding R33-A: "applied_lsn == last_lsn" does not prove history continuity.

Consider the reproduced sequence:

- LSN 5 starts an atomic group.
- Its closing record is torn and the group is discarded.
- A later independent record at LSN 6 is recovered successfully.

The proposed "applied_lsn", defined as the last record of the last complete group, can equal 6.

The existing "last_lsn" can also equal 6.

Therefore, the equality holds despite an abandoned atomic group at LSN 5.

A tail handshake based only on that equality can still advertise an apparently valid history containing an internal hole.

Required correction:

Track whether any incomplete atomic group was discarded within the relevant recovery history, independently of the last applied LSN.

Do not advertise a continuous replication history merely because the final accepted record and final observed record share an LSN.

Extend the proof obligations and regression tests to cover:

1. An incomplete group followed by a later complete record.
2. Matching final LSN and CRC despite an earlier missing group.
3. A reconnecting standby that already has the final LSN.
4. Rejection or safe reseeding rather than silent acceptance.
5. Full-range and partial-range disk catch-up requests.

The contract must establish valid complete-group continuity, not just agreement about the tail record.

Preserve the existing reproduction and evidence.

No production-code change is authorized by this review.

2. PR #258 — U-7 durable refusals

VERDICT: HOLD — TARGETED CONTRACT CLARIFICATION.

The crash reproduction is convincing.

C++ returned insufficient-funds and version-conflict refusals based on a mutation later lost during recovery.

The Rust shard API demonstrated the same issue. The current Rust TCP loop masked it because that implementation commits before releasing the batch's responses.

I support the proposed direction that state-dependent durable replies must not be released until the writes they observed satisfy the requested durability class.

However:

Finding U7-A: Request-only errors can implicitly reveal object existence.

The document classifies certain "E_UNKNOWN_OP" and "E_BAD_ARGS" responses as request-only and says they assert nothing about the object.

But execution reaches some of these error checks only after a successful object lookup.

Therefore, their presence can implicitly reveal that an object existed in memory, even if its creation was not yet durable.

Section 8, A-2 acknowledges this issue, but R-U7-4 does not resolve it.

Correct the classification or explicitly define a narrower guarantee with a justification.

Possible approaches include durability-gating responses that depend on successful lookup, or proving that the reply contract does not expose the existence distinction.

Also retain the explicit distinction between normal durable requests, "allow_undurable", and "Durability::APPLIED".

Do not approve R-U7-1 through R-U7-5 as a contract until the classification is internally consistent.

No engine change is authorized yet.

3. PR #260 — AFR-R-34 ObjectID reuse

VERDICT: HOLD — IMPORTANT CONTRACT ISSUE.

The investigation is substantial and the additional reproductions are valuable.

I support the narrow M1 improvement:

A refused create should not expose an ObjectID that the system cannot guarantee will remain permanently unique.

Returning a null ID on non-OK create responses is sensible API hygiene.

But the proposed overall disposition is not yet sufficient.

Finding ID-A: M1 does not resolve acknowledged ObjectID reuse.

The PR's own cases C7–C9 demonstrate histories where an ID returned with "OK" can later be reissued after failover.

C8 is particularly important because it involves the default ungated sync-degrade behavior.

An acknowledged ID later naming a different object creates an identity-aliasing risk.

That is distinct from losing an acknowledged mutation.

Do not weaken the original ObjectID non-reuse guarantee or treat identity aliasing as automatically acceptable merely because data loss is permitted in a particular degraded mode.

Separate two decisions:

1. Whether non-OK creates should return a null ID. Recommended: yes.
2. How permanent identity uniqueness is preserved or how unsafe promotion is refused when acknowledged creates have been lost.

Investigate control-plane lease blocks, persistent reservation history, and fail-closed promotion requirements before proposing a final identity contract.

Preserve all C1–C9 reproductions and the negative controls.

The ignored Rust tests are expected-failure evidence, not proof of a completed correction.

4. PR #261 — PostgreSQL B1 screening

VERDICT: APPROVE.

I independently inspected evidence on branch "r640-dc1-screen-pg".

The retained "status.txt" records all twelve PG-01 through PG-12 screens as successful and ends with "COMPLETE".

PG-11's retained evidence reports:

- 60,606 screening ops/s.
- 17,876 flush/FUA requests.
- 17,808 attributable to PostgreSQL.
- Correct effective configuration and binary identity.

PG-12 measured 60,101 ops/s; PG-09 measured 59,789.

Under the frozen selection rule, PG-11 is the accepted screening winner.

This is a configuration selection, not a counted B1 capacity result.

PR #261 may merge as documentation and evidence.

5. PR #252 — B1 runner and execution card

VERDICT: HOLD — TARGETED CORRECTIONS.

The runner correctly reflects much of the frozen B1 design: the two gated workloads, read/deposit latency requirements, settlement probes at 20% transfers, and resumable searches.

Before execution, address:

B1-A: Update the branch and revalidate CI.

The current PR head is based on an older main and GitHub reports a merge conflict. No completed CI runs were found for that exact head.

Resolve the conflict, preserve the frozen engine and criteria, and rerun the relevant tests at the final head.

B1-B: Record PG-11.

Now that PR #261 establishes PG-11 as the selected baseline, update the execution card accordingly.

B1-C: Decide the probe-minimum rule before counted execution.

B1 retains the strict minimums of 600 bisection probes and 3,000 confirmation probes.

At rates where the expected random sample equals the minimum, approximately half the runs can be classified invalid simply from sampling variability.

B2 addressed the same statistical problem with a preregistered owner amendment.

I recommend evaluating the equivalent tolerance for B1 before its first counted run, preserving the actual-sample miss threshold and every settlement SLO.

Any change requires a separately recorded owner-approved amendment. Do not silently apply B2's amendment to B1.

B1-D: Reconcile probe-validity enforcement.

The B1 judge explicitly checks minimum observations and misses, but does not separately enforce every probe-budget and skipped-probe invalidation condition described in the comparison plan.

Verify the final runner against all frozen probe-validity requirements and add targeted negative tests for any missing conditions.

B1-E: Non-gating Zipf point.

I accept recording the Zipf comparison as unavailable rather than modifying a pinned client after the freeze. Document the limitation without inventing a comparative result.

After these corrections, return the final runner and card for re-review.

Do not begin counted B1 runs until the corrected card is approved and cody gives the execution go.

6. PR #256 — Rust/C++ architectural comparison plan

VERDICT: HOLD — UPDATE THE PLAN.

The staged methodology is directionally appropriate.

The separation of in-process diagnostic comparisons from same-client, counted network comparisons is particularly important.

I also agree with:

- Independent Rust design against the authoritative specification.
- Correctness gates before performance comparisons.
- Separate storage-bound and CPU-bound diagnostics.
- No intrinsic language-performance claims without controlled comparisons.
- Separately authorized implementation increments.

However, this plan predates the newest confirmed findings.

Update its capability matrix, discrepancy register, dependencies and owner-decision table using PRs #257–#260.

In particular:

- AFR-R-33 is now an end-to-end demonstrated C++ replication-integrity defect, not merely an inferred storage issue.
- U-7 has deterministic crash-reproduction evidence and an unresolved request-error classification.
- ObjectID reuse includes acknowledged-ID histories and must not be treated solely as a refused-create issue.
- The final PR #255 benchmarks are exploratory, not counted, and should be described using their corrected normalization.
- Distinguish independent reviewers from multiple subagents of the same implementation model.

Do not authorize B-1/B-2/B-3 implementation increments by approving the plan document alone.

The criteria freeze, specific implementation slices and R640 campaign each retain separate authorization gates.

7. Required next handoff

Bring back one coordinated correction package, preserving the separate PRs and their provenance.

Priority:

1. Correct AFR-R-33's history-continuity design.
2. Resolve U-7's conditional-existence response classification.
3. Separate the null-ID-on-refusal change from permanent acknowledged-ID uniqueness.
4. Merge PR #261 and record PG-11.
5. Correct the B1 runner/card, including final-head tests and the probe-minimum decision.
6. Update PR #256 with the newly verified findings.

The three correctness investigations should not be conflated. Each requires its own guarantee, reproduction, correction and verification.

Do not expand the implementation scope.

Final summary

- PR #259: HOLD.
- PR #258: HOLD.
- PR #260: HOLD.
- PR #261: APPROVE.
- PR #252: HOLD.
- PR #256: HOLD.

These verdicts do not invalidate the underlying research. They identify specific corrections necessary to preserve SNC's guarantees and benchmark credibility.

The next goal is correctness-contract closure and a valid B1 execution gate, not a new architectural expansion.

— Codex Independent Review
