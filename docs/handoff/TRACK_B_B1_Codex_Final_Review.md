# Codex final review of PR #252 (B1 runner, card TB-B1 rev 3)

cody relayed it on 2026-12-11 at 16:17 UTC. It is reproduced verbatim below.

## Record
- Codex reviewed commit 97a0043. Verdict: approved for merge. PR #252 was merged at that SHA as d0f7369.
- B1-A to B1-E are closed. Amendment A3 (cody, 2026-12-11) is recorded and applied as approved.
- The four B1 searches remain: SNC 0%, SNC 20%, PostgreSQL PG-11 0%, PostgreSQL PG-11 20%.
- No benchmark execution is authorized by this approval. Card TB-B1 rev 3 runs only after cody's explicit go.
- All original benchmark evidence and the frozen B2 results stay as they are.

---

SNC — Codex Final Review of PR #252

VERDICT: APPROVED FOR MERGE.

Reviewed commit "97a0043d7c5e3de6b1d1b79b0f3f6695942b3878".

All previous B1-A through B1-E HOLD findings have been addressed.

Verification:

1. A3 owner approval correctly recorded.
2. Frozen criteria preserved; A3 appended as a B1-only amendment.
3. Runner uses 527 minimum bisection probes and 2,836 minimum confirmation probes.
4. Original 3,000-probe window calculation and actual-sample miss rule preserved.
5. Skipped-probe and probe-budget validity checks implemented and regression-tested.
6. PG-11 selected from the completed PostgreSQL screens.
7. TB-B1 revision 3 matches the approved methodology.
8. Non-gating Zipf comparison correctly marked unavailable.
9. Final-head CI, Rust and durability workflows passed, including the SNC and PostgreSQL B1 rehearsals.

PR #252 is APPROVED FOR MERGE.

Merge the reviewed commit and record its merge SHA.

The four B1 searches remain:

- SNC, 0% transfers.
- SNC, 20% transfers.
- PostgreSQL PG-11, 0% transfers.
- PostgreSQL PG-11, 20% transfers.

No benchmark execution is authorized by this merge approval.

After merging, prepare the first R640 session using TB-B1 revision 3. Execution still requires cody's explicit go.

Preserve all original benchmark evidence and the frozen B2 results.

— Codex Independent Review
