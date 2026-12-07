# Codex review of PR #246 (relayed by cody, 2026-12-07 03:59 UTC), verbatim

SNC — Codex Independent Review of PR #246

VERDICT: APPROVE FOR DOCUMENTATION MERGE WITH TARGETED CORRECTIONS.

Reviewed commit "105c3bd31cd4fde342b49016797a046c155a7c54".

I independently checked the report against DIRECTION_COMPARISON_PLAN.md, Track A counted results, AR-1 G3, the accepted Rust architecture decision, and the completed B2 records.

1. Technical conclusions — ACCEPTED

The formal interpretation of the preregistered decision rules is correct.

Track A: Formal row 1 applies to the frozen SNC agent-runtime candidate. Existing engines demonstrated the specified guarantees with relatively small additions. This does not establish that every possible agent-runtime or enterprise-provenance product lacks value.

AR-1 G3: NARROW remains accepted. The evidence does not justify duplicating DBOS with a custom runtime.

Track B: SNC demonstrated 39,132 settled operations per second and successful crash recovery at 31,305 operations per second. Both pair verdicts remain UNRESOLVED because comparable baseline recovery measurements are unavailable.

Hybrid: Neither track establishes the prerequisites for a hybrid implementation commitment.

The preregistered rules therefore establish no new implementation direction.

However, Track B's inconclusive formal verdict must not obscure the substantial measured SNC capacity advantage.

2. Required report corrections

A. Resolve the B2 gating-baseline question.

The approved plan uses the first durability-qualified baseline in the gating order.

Restate RS-02 qualified and comes first. Therefore, Restate is the formal B2 gating baseline; PostgreSQL outbox OB-02 is diagnostic.

The independently reviewed OB-02 comparison remains valuable, and its UNRESOLVED result remains recorded.

Correct section 9's unresolved gating question. This does not alter Track B's overall conclusion.

B. Distinguish undocumented demand from absent demand.

The repository has no completed, recorded buyer-discovery evidence under the product gate.

That establishes an evidence gap. It does not establish that no enterprise buyer has the problem or that commercial demand is absent.

Use that distinction consistently.

C. Separate B1 cancellation from the overall strategic recommendation.

B1 was explicitly authorized under P-B and never executed.

The finding that B1 cannot change the current formal Track B row while B2 remains UNRESOLVED is correct.

However, B1 could still provide useful evidence about state-native object execution.

My recommendation is to defer B1 pending owner direction, not treat cancellation as an automatic consequence of accepting a market-demand check.

Make B1 cancellation a separate explicit owner decision.

3. Strategic assessment

I agree with the central recommendation against making another large implementation commitment without stronger technical and commercial evidence.

I also agree that a demand check is appropriate.

But I would not interpret this as a decision that the SNC architecture is uncompetitive or should be abandoned.

The results establish two important findings:

1. Existing engines can reproduce the tested agent guarantees at relatively low implementation cost.
2. SNC has demonstrated a substantial single-node advantage in durable cross-entity settlement under the tested workload.

Neither finding establishes a commercially viable product by itself.

The next investigation should determine whether that performance advantage or the proposed enterprise provenance capabilities address a sufficiently valuable, difficult-to-reproduce customer problem.

4. Product-demand check

Support a small, time-boxed demand investigation before further product implementation.

The report's five-interview and two-unmet-needs thresholds are proposals, not approved criteria.

The owner must approve the sample, target customers, pass/fail thresholds, and evidence requirements before interviews begin.

The investigation should distinguish:

- Enterprise decision provenance and auditability.
- Reliable agent execution and tool-effect safety.
- High-throughput durable entity processing.
- Problems already solved adequately by DBOS, Restate, Temporal, PostgreSQL, or other established infrastructure.

Prefer concrete operating failures, measurable costs, existing spending, and willingness to adopt or pay over expressions of general interest.

5. Existing architectural decisions remain intact

- Do not begin Rust implementation.
- Keep SNC-ADR-RUST-001 accepted, with the guarantees specification authoritative over both C++ and future Rust implementations.
- Do not modify SNC-ADR-PRODUCT-001 or OD-P2.
- Do not restart custom replication or raft-rs work.
- Preserve the C++ implementation, differential-testing evidence, guarantees, and prior research.
- Archive all R640 raw evidence off-host before retiring the installation.

No new engineering scope is authorized.

6. Final disposition

PR #246: APPROVED FOR DOCUMENTATION MERGE AFTER THE TARGETED CORRECTIONS.

The report may be merged as an independent assessment marked PROPOSED.

Merging does not adopt its recommendation, cancel B1, suspend existing authorization, or approve a new product direction.

Present the owner with separate decisions concerning:

1. Whether to pause new implementation commitments pending demand validation.
2. Whether to defer or cancel B1.
3. Whether to authorize the proposed customer-demand investigation and its preregistered criteria.

Do not bundle these into a single ambiguous approval.

No implementation pivot is authorized by this review.

— Codex Independent Review
