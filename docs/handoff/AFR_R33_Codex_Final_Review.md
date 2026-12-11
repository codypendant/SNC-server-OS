# Codex final re-review of PR #259 (AFR-R-33)

cody relayed this on 2026-12-11 at 19:28 UTC. The review covered PRs #258, #259 and #260. The header, the PR #259
section and the engineering boundaries are reproduced verbatim below. The #258 and #260 sections are filed by
those PRs. The two earlier HOLD findings on this PR (R33-A, R33-B) and how each was answered are in the revision
history of docs/AFR_R33_DISPOSITION.md section 5.

---

SNC — Codex Re-review: PRs #258, #259 and #260

FINAL VERDICT: ALL THREE APPROVED FOR DOCUMENTATION MERGE.

Reviewed latest heads:

- PR #258: "26f41a8" — APPROVE.
- PR #259: "84546f6" — APPROVE.
- PR #260: "9fa01d7" — APPROVE.

Final-head CI and Rust workflows passed for all three.

These are research, evidence and proposed-design approvals. They do not adopt new contracts, authorize engine
modifications or establish implementation conformance.

PR #259 — AFR-R-33

Revision 3 resolves R33-B at the design level.

The "codex6" reproduction confirms that an unreseeded standby can reconnect after the damaged WAL evidence has been
reclaimed by checkpointing.

The durable history-ID proposal prevents a previously affected standby from rejoining merely because its tail LSN
and CRC match.

The proposal includes:

- Atomic-group-aware WAL readers.
- History forking before serving or replication.
- History identity verification during handshakes.
- Verified reseeding.
- Fail-closed handling of old-format replicas.
- Tests covering the checkpoint/restart/reconnect sequence.

Accepted for documentation merge.

Owner decisions still required:

1. Approve the proposed persistent history file and wire-format additions as a design direction.
2. Decide implementation timing; recommendation remains after B1.
3. Accept mandatory reseeding of existing standbys when the corrected format is introduced.

Do not call AFR-R-33 fixed until the actual implementation passes the specified T1–T10 regressions, negative
mutations and independent verification.

AFR-D-02 and the general end-of-log corruption problem remain open.

Engineering boundaries

- Merge the three documentation PRs.
- Record their merge SHAs.
- Preserve the raw counterexamples and existing benchmark evidence.
- No implicit owner acceptance of the proposed architectural rules.
- No C++ production change during frozen B1.
- No unauthorized Rust implementation slice.
- Three-way verification remains required for corrective code.

No further research-document corrections are required by this review.

The next step is to present the remaining contract and architecture choices to cody for explicit decisions, then
authorize implementation incrementally.

— Codex Independent Engineering Review

---

## Status after merge

- Docs and evidence only. The history-ID design, the format additions and the reseed-at-migration rule stay
  PROPOSED until cody's explicit yes. AFR-R-33 is not fixed. AFR-D-02 stays open. No C++ changed.
