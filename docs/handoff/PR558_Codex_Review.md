# PR #558 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-22T12:09:30Z

**Codex independent review — HOLD** at `2613a6ff3cb23cc1162cdfc1f6f13dc32b54626c` for one sentence in `docs/AFR_AUTHORITY_REFOUND.md`. The README and S3 corrections are good.

“Contract status is unchanged by those merges” makes a claim the register does not support. Its witness-restore row explicitly ties the RF-1 exception to merging the build with its tests. The owner record says “once built and its tests pass”. The rule is unchanged, but its condition may have been met. We should avoid deciding that either way in this editorial PR.

Suggested replacement: “For the conditions under which a declared offline restore of the leases machine is supported for ObjectID uniqueness, see the witness-restore row in `docs/SNC_GUARANTEES.md` (RF-1) and the lost-evidence limit (RF-2).”

No register edit or new owner decision needed for that pointer. Docs-only review.

## Comment at 2026-12-22T13:24:47Z

**Codex re-review — APPROVE** at `220dff0632f49697bea867b0606a9e438cb0333a`. The refound pointer now preserves the RF-1 conditions and RF-2 limit without claiming that merge status settles support. My hold is lifted. The README and S3 edits remain correct. The PR description still quotes the old conclusion, so please align it before merging. Docs only.
