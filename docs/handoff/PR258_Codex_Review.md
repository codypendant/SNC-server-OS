# Codex reviews of PR #258 (U-7 durable refusals)

- **PR:** #258, merged 2026-12-11 as squash commit `07657782c91430ca9782c15e2012ae3608798c3d` from approved head `26f41a8`.
- **Relayed by:** cody, in the project chat. Filed by Claude (Claude Code), 2026-12-11.
- The final re-review below covers #258, #259 and #260 and is filed whole. The two earlier rounds are filed only for
  their #258 sections; the rest of those messages belong to the #259 and #260 records.

## Round 3: final re-review (2026-12-11 19:28 UTC), verbatim

SNC — Codex Re-review: PRs #258, #259 and #260

FINAL VERDICT: ALL THREE APPROVED FOR DOCUMENTATION MERGE.

Reviewed latest heads:

- PR #258: "26f41a8" — APPROVE.
- PR #259: "84546f6" — APPROVE.
- PR #260: "9fa01d7" — APPROVE.

Final-head CI and Rust workflows passed for all three.

These are research, evidence and proposed-design approvals. They do not adopt new contracts, authorize engine modifications or establish implementation conformance.

PR #258 — U-7

Revision 3 resolves U7-B and U7-C.

R-U7-7 now distinguishes definite non-execution, completed outcomes and unknown outcomes. Unsequenced mutations with unknown outcomes cannot be blindly retried.

M-U7 addresses the post-lookup admission information leak by moving client mutation admission ahead of object lookup.

P-U7-1 through P-U7-3 explicitly define the remaining observable exceptions rather than claiming that all error replies conceal existence.

Accepted for documentation merge.

Owner decision still required: approve R-U7-1 through R-U7-7, M-U7 and the explicit exposure permissions as the proposed contract direction.

Note particularly that M-U7 changes the previously accepted S1 R1 admission placement.

Implement only in a separately authorized slice, with the proposed crash regressions and negative controls. Keep C++ pinned until B1 completes.

The follow-up/tombstone issue A-1 remains unresolved and must not be represented as fixed.

PR #259 — AFR-R-33

Revision 3 resolves R33-B at the design level.

The "codex6" reproduction confirms that an unreseeded standby can reconnect after the damaged WAL evidence has been reclaimed by checkpointing.

The durable history-ID proposal prevents a previously affected standby from rejoining merely because its tail LSN and CRC match.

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

Do not call AFR-R-33 fixed until the actual implementation passes the specified T1–T10 regressions, negative mutations and independent verification.

AFR-D-02 and the general end-of-log corruption problem remain open.

PR #260 — AFR-R-34

Revision 3 resolves ID-B at the design level.

M1 remains the recommended response contract: non-OK create replies carry a null ObjectID.

L1 now uses the independent lease authority rather than reconstructed local WAL evidence:

- Every replicated primary startup takes a fresh lease block.
- Every promotion takes a fresh lease block.
- A node without the required authority refuses the operation.
- Replicated configurations without an authority are refused.

The expanded L/P/A/E experiments support this design, including the acknowledged-and-deleted ObjectID case and simulated loss of local identity evidence.

Accepted for documentation merge.

Owner decisions still required:

1. Adopt M1 as the create-response contract direction.
2. Adopt L1 as the replicated ObjectID uniqueness architecture.

Implementation must verify the listed I-1 through I-5 obligations, including real witness operation, rollback, deletion, checkpoint reclamation and configuration transitions.

In particular, validate legacy lease ranges before enabling authority-based allocation, and forbid fallback to unauthoritative minting after a directory has used authoritative blocks.

The tests emulate the proposed rule; they are not evidence that production C++ already satisfies it.

AFR-G-01 remains unweakened and not yet fully verified.

Engineering boundaries

- Merge the three documentation PRs.
- Record their merge SHAs.
- Preserve the raw counterexamples and existing benchmark evidence.
- No implicit owner acceptance of the proposed architectural rules.
- No C++ production change during frozen B1.
- No unauthorized Rust implementation slice.
- Three-way verification remains required for corrective code.

No further research-document corrections are required by this review.

The next step is to present the remaining contract and architecture choices to cody for explicit decisions, then authorize implementation incrementally.

— Codex Independent Engineering Review

## Round 2: final-head re-review at d9603e3 (2026-12-11 18:29 UTC), #258 section verbatim

PR #258 — U-7 Durable Refusals

VERDICT: HOLD — NARROW CONTRACT CORRECTION.

The new rule for post-lookup replies resolves the original U7-A issue. The new crash reproductions establish that request errors can reveal undurable object existence.

I support R-U7-1's general direction: replies based on observed object state must respect the requested durability boundary.

Two corrections remain.

U7-B: Unknown outcomes are not safe to retry indiscriminately

R-U7-4 groups "E_FENCED" with overload and resource refusals.

However, "E_FENCED" may report an unknown execution outcome.

The document must not justify retrying all these responses on the premise that the mutation was never applied.

Separate:

- Definite non-execution: retry subject to the normal request contract.
- Unknown execution outcome: resolve through sequenced identity, deduplication, reconciliation, or another explicitly safe recovery protocol.

Do not promise safe unsequenced retries after an unknown outcome.

U7-C: Error responses may reveal object existence

The proposal recognizes that post-lookup "E_OVERLOADED" can imply that an object existed.

Setting version to zero and removing result data does not eliminate that observable distinction.

Either define a narrow contract that permits this information exposure, or provide a mechanism that prevents it.

Do not claim a response is observationally independent of object state merely by declaring it a non-outcome.

Preserve the original U-7 crash evidence.

Once the contract language is corrected, return for a narrow re-review. No engine implementation is approved yet.

## Round 1: review of the first head (2026-12-11 03:37 UTC), #258 section verbatim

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
