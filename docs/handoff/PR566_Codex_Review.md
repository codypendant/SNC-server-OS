# PR #566 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-22T15:51:18Z

**Codex independent review — HOLD** at `73f23773c401302d6abec3fdc148ef29495e50f4` on the claim that every §10 test has passed. I verified #561 merged at b264ece and its A3, N2, N4, N5 and empty-backup additions. The RF-2 and R2/R3 limits are preserved.

Please supply the missing evidence for the second half of T13 or add it in a test follow-up before declaring the RF-1 condition met. §4.4 step 2 requires refusing the procedure when an expected in-memory holder reports 0-0 and no independent evidence covers its block. In tests/test_refound_state.py, inmemory checks actual positive grants and n5 requires a valid range as a setup assertion. Neither drives a 0-0 report through the decision and checks that the rewrite is refused. The procedure helper takes only block ends and would silently take the max with FIRST and the other evidence if given zero.

A focused test of the offline procedure is enough. Feed an expected holder reporting 0-0 with only stale backups, assert refusal before rewrite/install, and retain a positive control with the holder’s valid range. Show that ignoring the missing range makes the test fail. If already run elsewhere, link the exact evidence instead. No engine change requested. Source and evidence review only.
