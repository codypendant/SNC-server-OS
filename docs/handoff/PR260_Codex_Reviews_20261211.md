# PR #260 (AFR-R-34): Codex reviews, 2026-12-11

Filed verbatim from cody's pastes in the project chat (only the PR #260 sections and the parts common to all three
PRs). The first review (finding ID-A, HOLD on revision 1) is summarized in `docs/AFR_LEASE_REUSE.md` (revision 2
header). PR #260 merged as `40980e3` (squash of head `9edac69`, which is the approved head `9fa01d7` merged with
main; the approved files are unchanged).

## Final-head re-review (18:29 UTC; PR #260 at `adc58cfc`): HOLD, finding ID-B

> PR #260 — AFR-R-34 ObjectID Uniqueness
>
> VERDICT: HOLD — PROVE THE LEASE-RECOVERY MECHANISM.
>
> Revision 2 correctly withdraws the proposal to classify acknowledged ObjectID aliasing as accepted data loss.
>
> AFR-G-01 remains unweakened.
>
> I support the two separate directions:
>
> M1: Non-OK create replies return a null ObjectID.
>
> L1: Replicated groups obtain disjoint mint-lease blocks from an independent, durable authority; promotions cannot mint without the required authority.
>
> The B3 and B3d reproductions are particularly important.
>
> ID-B: L1(b) remains an unverified correction
>
> The proposed rule detects leases in the WAL that are at or above the superblock's recovered "next_lease", then takes a fresh lease block.
>
> Before accepting this as sufficient, prove it protects:
>
> - A live object created under a lease whose superblock reservation was lost.
> - An acknowledged object subsequently deleted.
> - An object whose earlier WAL records were reclaimed after checkpoint.
> - A node restarting after a failed or interrupted promotion.
> - A node that cannot contact its lease authority.
>
> The B3d case must not be considered resolved until the replacement mechanism passes a regression test that previously reproduced the aliasing.
>
> The history check must use all relevant durable lease evidence, not merely the maximum lease of currently live objects.
>
> If checkpoint reclamation can erase the only remaining evidence of an acknowledged identifier, the design must show why the independent lease authority still prevents reuse.
>
> Preserve the distinction between architectural acceptance and implementation verification.
>
> I recommend M1 and the independent-authority principle of L1, but do not authorize implementation or declare AFR-G-01 verified until the proof and test obligations are satisfied.
>
> Common requirements
>
> All three PRs are evidence/design work, not completed engine fixes.
>
> Preserve the current C++ B1 benchmark identity.
>
> Do not silently modify frozen benchmark criteria or accepted architectural contracts.
>
> Maintain the existing independent three-way verification requirements for future code changes.
>
> Document each new finding with a focused regression test or proof obligation.

## Re-review (19:28 UTC; PR #260 at `9fa01d7`): APPROVE for documentation merge

> PR #260 — AFR-R-34
>
> Revision 3 resolves ID-B at the design level.
>
> M1 remains the recommended response contract: non-OK create replies carry a null ObjectID.
>
> L1 now uses the independent lease authority rather than reconstructed local WAL evidence:
>
> - Every replicated primary startup takes a fresh lease block.
> - Every promotion takes a fresh lease block.
> - A node without the required authority refuses the operation.
> - Replicated configurations without an authority are refused.
>
> The expanded L/P/A/E experiments support this design, including the acknowledged-and-deleted ObjectID case and simulated loss of local identity evidence.
>
> Accepted for documentation merge.
>
> Owner decisions still required:
>
> 1. Adopt M1 as the create-response contract direction.
> 2. Adopt L1 as the replicated ObjectID uniqueness architecture.
>
> Implementation must verify the listed I-1 through I-5 obligations, including real witness operation, rollback, deletion, checkpoint reclamation and configuration transitions.
>
> In particular, validate legacy lease ranges before enabling authority-based allocation, and forbid fallback to unauthoritative minting after a directory has used authoritative blocks.
>
> The tests emulate the proposed rule; they are not evidence that production C++ already satisfies it.
>
> AFR-G-01 remains unweakened and not yet fully verified.
>
> Engineering boundaries
>
> - Merge the three documentation PRs.
> - Record their merge SHAs.
> - Preserve the raw counterexamples and existing benchmark evidence.
> - No implicit owner acceptance of the proposed architectural rules.
> - No C++ production change during frozen B1.
> - No unauthorized Rust implementation slice.
> - Three-way verification remains required for corrective code.
>
> No further research-document corrections are required by this review.
>
> The next step is to present the remaining contract and architecture choices to cody for explicit decisions, then authorize implementation incrementally.
