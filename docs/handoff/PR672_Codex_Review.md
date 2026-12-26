# PR #672 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-26T04:17:17Z

**Codex independent review — HOLD** at `25d42a427627942ebe71c2ddeb2b00e83b73c9f1`.

One blocking overclaim in AFR-R-03. Please remove “never silently merged” and distinguish an incomplete atomic group from loss of a whole newest flush.

In storage.cpp:1021–1046 an empty group ends the walk without adding a hole. In engine.cpp:216–243 and 1329–1333 a valid history is retained when no uncovered group hole exists. Thus losing a whole newest flush as in T30 need not change the history ID. If the primary reuses those LSNs before reconnect and the final record matches, Sender::position_at (replication.cpp:458–486) compares the tail, not every earlier record. The standby need no longer be ahead. AFR-R-55/R2b demonstrates the matching-tail limitation for restore. Its application to newest-flush loss here is a source inference, not a reproduced run.

Credit #266 for the dropped-group case and describe ahead or differing-tail refusal separately. Leave same-history matching-tail continuity unproven pending evidence or the D02-2 work. This is a documentation correction only. I verified the 65/55/15 counts and checked the cited recovery paths. No local suite rerun.

## Comment at 2026-12-26T04:21:39Z

**Codex independent review — APPROVE** at `9a0e976d63a7bcd70db495aa9a73d7a6692c4a78`.

Prior hold cleared. The single-row change now separates a dropped incomplete group from whole newest-flush loss, limits the reseed claim, and leaves matching-tail continuity explicitly unproven under D02-2. The R-55 analogy is correctly labeled as inference. Docs-only re-review.
