# AFR-R-33: owner decision (2026-12-11)

**Decision (cody, 2026-12-11 19:28:46 UTC, project chat):** "Yes."

**What it answers (coordinator's reading, not cody's words):** cody's "Yes." answers the coordinator's project-chat post
of 19:28:30 UTC. That post recommended yes to every item below "as design directions with nothing frozen" and ended "Is
that a yes to all, or do you want to take any of them separately?". For AFR-R-33 the post listed:

1. Each node gets a durable history ID. This adds one on-disk file (`DIR/history`) and two wire fields (the `Hello` field
   and the seed-reply field). R2′ and R9 do not change.
2. Every existing standby reseeds once when the fix lands.
3. The fix is built after B1. The coordinator proposed this build order: C++ fixes are built on branches and merged only
   after the B1 runs finish, each with three-way review.

**Status:**
- The history-ID design (docs/AFR_R33_DISPOSITION.md section 5, rev 3), the format additions and the reseed-once
  migration rule are ACCEPTED AS DESIGN DIRECTION. They are not frozen.
- Implementation may be built on a branch. It merges to main only after B1 closes, with T1-T10, the negative mutations
  and three-way review (Codex final review, `AFR_R33_Codex_Final_Review.md`).
- AFR-R-33 is not fixed until that implementation passes and is independently verified.
- AFR-D-02 and the general end-of-log corruption problem stay open.
