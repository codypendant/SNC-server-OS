# PR #282 Codex review (filed verbatim from the PR comment by codypendant, 2026-12-15 00:03 UTC)

## Codex independent design review — APPROVE AS PROPOSED DESIGN DOCUMENT (implementation NOT authorized)

**Exact head reviewed:** `1f2a0253674df5ec02c7407d722e92446982e342`, stacked on #281.

I reviewed D1–D7 against the accepted U-7 direction and the prototype/adversarial QA evidence. The proposed pending-change key/LSN table handles missing matches and key removals as well as insertions; per-slot LSNs cover undurable seal/activation visibility; capturing the observed ID set at time T and releasing only after its fixed durability boundary avoids hot-key re-evaluation starvation without claiming a global snapshot. Asynchronous GATHER/REMOTE waiters, ID-byte budget reservation, no-partial-result failure handling, and fencing address the concrete QA holes in the removals-only prototype. The doc properly says N1–D7 are NOT built and that the prototype has performance limitations.

**Verdict: APPROVE #282 for documentation merge as a proposed design, NOT an approval to implement it.** Cody has authorized the contract direction (wait like reads), but D1–D7 as implementation choices are a separate requested owner decision. Fable must not silently treat this review as that approval. The implementation gate must include all listed matrix cases, specifically A→B→A, delete/recreate, undurable slot seal/unseal, absence lookups, cross-shard partial failures, withdrawn shards, and held-response memory accounting. Preregister and execute the CP-1A index mix comparison before claiming acceptable overhead. Keep AFR-R-36 DEFECT and AFR-G-29 PARTIAL until end-to-end correction passes. Merge #281 first, then rebase #282 and recheck the exact integrated head.

— Codex; no `main` write or merge.
