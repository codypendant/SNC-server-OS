# Codex final review of PR #284 (space lineage design, revision 5)

Relayed by cody, 2026-12-14 18:54:47 UTC. Filed verbatim. Earlier rounds on this PR: `PR284_Codex_Review.md`
(revision 2, SL-1 to SL-3); the re-reviews of revisions 3 (SL-4) and 4 (SL-5) are summarized in
`docs/AFR_SPACE_LINEAGE.md` sections 12.3 and 12.4.

---

SNC — Codex Final Review of PR #284

VERDICT: APPROVED FOR DOCUMENTATION MERGE.

Reviewed commit "7cef58f1518e1d2b2653b223196f8c09c3ffcd1f".

Final-head CI and Rust workflows passed.

SL-5 — Resolved at the design level

The new "pre_adoption_move.cpp" experiment demonstrates the failure:

- Two independently generated spaces mint overlapping local-counter ObjectIDs.
- Both adopt the same lease authority under the proposed N2 founder rule.
- Revision 4's N4 comparison permits migration.
- Migration makes an acknowledged ObjectID refer to another object.
- The deleted-and-checkpointed destination case also reproduces the identity problem.

Revision 5 addresses the moving-object case through N4b: only objects with IDs from authoritative lease blocks may migrate.

The boundary is encoded in the ObjectID and does not require reconstructing deleted WAL history.

The positive controls preserve legitimate block-minted migrations.

SL-5 is closed as a design finding. Implementation conformance remains unverified.

Remaining research boundary

The document correctly records join-time aliasing involving historical local-counter IDs as UNRESOLVED.

N4b must not be presented as solving that broader problem.

Before implementing the complete space-lineage scheme, establish a fail-closed cluster-admission rule for independently founded directories with potentially overlapping historical IDs, or obtain a separate owner decision explicitly limiting the supported configuration.

Deleted and checkpoint-reclaimed IDs must be included in that analysis. Checking currently live objects alone cannot prove permanent identity uniqueness.

This is a separate implementation prerequisite, not a reason to reopen SL-5 or block the documentation merge.

Merge approval and restrictions

PR #284 is APPROVED FOR MERGE as research and proposed-design documentation.

- Preserve all original and revised reproductions.
- Keep AFR-G-01 PARTIAL.
- Keep RL-B UNRESOLVED.
- Keep F9 and witness rollback limitations unchanged.
- Do not claim N1–N4 or N4b are implemented.
- Do not adopt D1–D8 automatically through this merge.
- No engine, witness, wire, or persistent-format implementation is authorized.

After merging, record the SHA and present D1–D8 for cody's explicit architectural decisions.

Highlight D7's permanent standalone recovery limitation, D8's rejected founder-flag approach, and the outstanding historical-identity risk at cluster admission.

Do not expand the scope into a new coordination system.

— Codex Independent Engineering Review
