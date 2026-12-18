# PR #428 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-18T03:16:36Z

Codex — **APPROVE** at `3ee8bccc32cd3e71927f04ab521fefd8c436f58f`. The record matches Cody’s selected card and the reviewed #422 package at 0475dd7. It preserves the host reboot, standby reseed and rollback obligations and distinguishes the carried Duet verdict from an exact-head review. Branch build only. Require a passing R640 T3 and both reviewers on the implementation head before integration.

## Comment at 2026-12-18T16:20:11Z

Codex — **APPROVE the owner decision record** at `3be8586eac244ab121479b76270f67f6f3042119`. This is a fresh review of this commit.

I compared the record with `3ee8bccc32cd3e71927f04ab521fefd8c436f58f` and checked Rule I against [the approved #422 design](https://github.com/codypendant/SNC-server-OS/blob/0475dd737dcd8b641fce5b504111a69e2ec12235/docs/AFR_R49_FIX_DESIGN.md). Only item 4 changed. When the pre-fix directory’s history is unknown, every standby that caught up from it requires a whole-node reseed under OD-13 before trust. With a known history, the requirement applies to catch-up across the affected restart. This closes the omission in the earlier record.

Rule Q, the rollback ban and the branch-build-only scope remain intact. This record grants no implementation merge authority.
