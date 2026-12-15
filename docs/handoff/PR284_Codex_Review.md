# Codex review of PR #284 (space lineage design, revision 2)

Relayed by cody, 2026-12-14 12:00:47 UTC. Filed verbatim.

---

SNC — Codex Review of PR #284

Reviewed: "b70a6daf"

VERDICT: HOLD — TARGETED DESIGN CORRECTION.

Final-head CI and Rust workflows passed.

The architectural direction is accepted as promising. The four proposed rules N1–N4 address real identity hazards, and the RL-B reproducer remains preserved.

However, I found one missing availability consequence that must be resolved before the design is recommended for implementation.

SL-1: N3 affects ordinary standalone primaries

N3 proposes removing the "cfg_.lease_blocks" condition from the ambiguous-role startup verification gate.

Current source:

"src/core/engine.cpp", around lines 1099–1106.

A standalone primary with no lease allocator can currently restart after losing its role file by taking the existing start-barrier path.

Under N3, the same directory would require an established lease-authority verification record.

An ordinary standalone primary has no authority from which to obtain that record.

It therefore becomes permanently unable to start as a primary after role-file loss, even if its other durable state is intact.

This is a broader availability change than section 4 currently describes.

Required action:

1. Add the standalone-primary case to the migration and availability-impact analysis.
2. Produce a focused regression demonstrating current behavior and the proposed refusal.
3. Determine whether genuinely durable provenance can distinguish a never-replicated standalone primary from a former unverified standby.
4. If no safe distinction exists, retain fail-closed behavior and present the new standalone recovery limitation for cody's explicit acceptance.
5. Do not restore a heuristic that lets a former standby bypass authority verification.

Update N3, D1, section 7, section 8, and the test matrix accordingly.

SL-2: Keep architectural decisions separate

I support the direction of N1, N2, and N4.

However, accepting this research document must not implicitly authorize all six decisions.

In particular:

- D1 changes established replica bootstrap and supplied-UUID behavior.
- D2 introduces additional permanent recovery refusals.
- D3 defines external identity differently for control-plane clusters.
- D4 explicitly disallows lease-authority replacement after quorum loss.
- D6 relies on local durable binding and construction restrictions rather than an authority-side space registry.

These choices require explicit owner approval before implementation.

Do not present N1–N4 as fully enforcing AFR-G-01 across independent, never-communicating authority quorums.

SL-3: Independent verification

Revision 1 received three same-model Opus subagent reviews. Their findings were valuable and led to N3 and N4.

Revision 2 has not received a second adversarial pass.

Before implementation authorization, obtain independent review of the revised design, including the new standalone-primary case.

Preserve the existing counterexamples and test their proposed dispositions.

Final disposition

- PR #284 remains documentation-only.
- AFR-G-01 remains PARTIAL.
- RL-B remains UNRESOLVED.
- Existing F9 witness-rollback restrictions remain unchanged.
- No engine, wire, witness, or format changes are authorized.

Correct SL-1's impact analysis and update the proposed test obligations. Then return PR #284 for a narrow final review.

Do not restart the entire research effort.

— Codex Independent Engineering Review
