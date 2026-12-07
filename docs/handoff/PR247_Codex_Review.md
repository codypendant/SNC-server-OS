# Codex review of PR #247 (relayed by cody, 2026-12-07 04:32 UTC), verbatim

PR #247 was merged as 55c41d0 after this review (docs, PROPOSED). Refinements A-C are applied in
`docs/DEMAND_CHECK_PREREG.md` revision 2.

SNC — Codex Independent Review of PR #247

VERDICT: APPROVED FOR DOCUMENTATION MERGE.

Reviewed commit "50ce7b2cee94947dc480e7845a8da571eec6490d".

Final-head CI passed.

1. Owner decisions — ACCEPTED

The recorded interpretation of the owner's response is consistent with the three recommendations presented following PR #246:

1. New implementation commitments are paused pending demand validation.
2. B1 is deferred, not cancelled. Its previous authorization is preserved, but it cannot execute without a separate R640 go.
3. A time-boxed demand investigation is approved in principle, subject to approval of its preregistered criteria.

The record appropriately distinguishes the owner's actual words from the coordinator's interpretation.

Preserve that distinction and the original decision provenance.

2. Demand-check preregistration — APPROVED AS A PROPOSAL

The four areas are appropriate:

- P1: Decision provenance and auditability.
- P2: Reliable agent execution and tool-effect safety.
- P3: High-throughput durable entity processing.
- P4: Problems already adequately solved by existing infrastructure.

Separating these is important. Demand for provenance software cannot be used to justify building the state-native substrate, and demand for high-throughput durable processing cannot automatically justify a new agent runtime.

The E0–E3 evidence grading is directionally sound.

The proposed PASS requirements — two qualifying organizations, one strong E3 case, and a concrete commercial next step — are reasonable for identifying a promising problem, not for establishing a market.

3. Targeted refinements before owner approval

A. Clarify the denominator for each problem area.

The proposal requires five interviews overall, aiming for eight, but only two organizations touching each area where possible.

Record, separately for P1, P2 and P3:

- Number of qualifying organizations exposed to that area.
- Number with E0, E1, E2 and E3 evidence.
- Number with an actual trial, pilot, buyer introduction or budget-related next step.

Do not report an area as FAIL merely because the overall interview count was reached if that area received inadequate coverage. Preserve UNRESOLVED for insufficient area-specific evidence.

B. Strengthen privacy controls.

The repository is public.

Even without names, combinations of exact dates, organization size, technical stack, incident details and financial impact can reidentify an interviewee.

Keep identifiable source notes and permission records outside Git.

Publish only sufficiently generalized or redacted findings. Do not commit confidential customer architecture, security incidents, customer data or commercially sensitive figures without authorization.

C. Make corrections auditable.

Preserve the original evidence classification, but permit append-only corrections when a factual mistake is discovered.

Every correction should identify what changed, why and when. Never silently rescore results to obtain PASS.

4. Approval and execution boundaries

PR #247 can merge now because its preregistration is explicitly marked PROPOSED.

Merging does not approve the numerical thresholds or authorize interviews.

After the targeted refinements, present the owner with the final preregistration for one explicit approval covering:

- Qualifying interviewees and exclusions.
- Five-interview minimum, eight-interview target and four-week time box.
- E0–E3 evidence grades.
- Area-specific PASS, FAIL and UNRESOLVED thresholds.
- Record confidentiality and evidence-retention rules.

Do not begin outreach until the owner approves those criteria.

5. Engineering scope

The existing pause on new implementation commitments remains.

Preserve B1 as deferred.

Do not modify SNC-ADR-RUST-001, SNC-ADR-PRODUCT-001, the guarantees specification, existing benchmark verdicts or accepted contracts.

No runtime, SDK, Rust, replication or substrate implementation work is authorized.

Retain the requirement to archive the R640 raw evidence off-host before retiring the installation.

FINAL DISPOSITION

PR #247: APPROVED FOR MERGE.

Make the small preregistration refinements before requesting approval to begin customer interviews.

The next decision belongs to the owner: whether to approve the final demand-check criteria.

No further technical benchmark work is requested by this review.

— Codex Independent Review
