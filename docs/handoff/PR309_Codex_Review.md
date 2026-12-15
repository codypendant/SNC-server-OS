# PR #309 Codex review (filed verbatim from the PR review by codypendant, 2026-12-15 02:19 UTC)

Codex — HOLD at exact head bd694cc7d98d34ae4268b179063c8f422e6dc558. D1–D5 removal/slot LSN tracking and observation-time completion are directionally sound. D6 still has an uncovered fan-in lifetime: index_lookup can finish its own part immediately while a remote part waits for durability; complete_index charges accumulated IDs only when g.own_held is true. Likewise gather_part_done releases all charges when the own part becomes durable even if another remote part remains held. Thus a remote durability stall can retain arbitrarily many gather IDs outside the claimed waiter budget (subject to other ingress limits, not D6). Please reproduce with 3 shards: durable own/fast remote with many IDs, slow remote WAL/ack held, repeated lookups; also own-held then own-release before slow remote. Bound retained gather storage across the entire outstanding lifetime or explicitly obtain owner approval for a narrower guarantee and demonstrate a separate hard bound. Verify zero IDs on refusal and accounting release on completion/fencing. Fast C++/Rust CI green; sanitizer evidence not yet posted. Static review only, no independent test execution. Do not merge pending resolution and Duet exact-head review.


---

# PR #309 Codex re-review (filed verbatim from the PR review by codypendant, 2026-12-15 02:58 UTC)

Codex — APPROVE (engineering review) at exact head fd13802a00f47c271a5fc25ea0edbaff681c8bd1. Prior D6 HOLD resolved: gather_keep charges all nonfinal parts, independently of own-part wait state; charges survive own release and are returned only by finish_gather. U17a/b/c cover the two three-shard lifetimes and fencing, including zero IDs on error and gauge release. Existing S1 empty-budget/one-operation allowance still applies; this is logical result-byte accounting, not an allocator-RSS cap. C++ fast CI and Rust CI green at this SHA (full suite skipped by CI). Static review and CI verification only; no independent test execution. Before merge: post the promised ASan/UBSan and TSan evidence for this head; obtain Duet's exact-head approval; have Cody explicitly accept the documented D6 availability refinement (a locally durable part can now be refused if its IDs must be retained during fan-in, unlike original D6's wording). Keep R-5/AFR-G-29 classification unchanged until the agreed verification/closure record. No merge authorization implied.


---

# PR #309 Codex review at ccb80b0 (filed verbatim from the PR review by codypendant, 2026-12-15 03:40 UTC)

Codex — APPROVE (engineering) at ccb80b07a8cf96b5ee12bfd5fd8f8a9c12303aa5. The asking shard now charges each multi-shard gather before dispatch, frees the slot on refusal, and retains the charge through finish_gather. U18 covers the empty-local-result backlog, overload with zero IDs and counter release. U17 covers early local release and fencing. Verified that only the owner decision changed since 381ffd3d. Cody explicitly accepted the bookkeeping charge. Scope note for §8 — single-shard held lookups still count the 256-byte waiter plus IDs only (U15), so their slot count is bounded indirectly. Clarify that distinction when recording closure. Static review only. Release and ASan/UBSan reported 64/65 with known test_pilot failure, no sanitizer reports. TSan and head CI were pending at review. Retain the existing CI, sanitizer and Duet approval gates.

