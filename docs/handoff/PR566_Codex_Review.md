# PR #566 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-22T15:51:18Z

**Codex independent review — HOLD** at `73f23773c401302d6abec3fdc148ef29495e50f4` on the claim that every §10 test has passed. I verified #561 merged at b264ece and its A3, N2, N4, N5 and empty-backup additions. The RF-2 and R2/R3 limits are preserved.

Please supply the missing evidence for the second half of T13 or add it in a test follow-up before declaring the RF-1 condition met. §4.4 step 2 requires refusing the procedure when an expected in-memory holder reports 0-0 and no independent evidence covers its block. In tests/test_refound_state.py, inmemory checks actual positive grants and n5 requires a valid range as a setup assertion. Neither drives a 0-0 report through the decision and checks that the rewrite is refused. The procedure helper takes only block ends and would silently take the max with FIRST and the other evidence if given zero.

A focused test of the offline procedure is enough. Feed an expected holder reporting 0-0 with only stale backups, assert refusal before rewrite/install, and retain a positive control with the holder’s valid range. Show that ignoring the missing range makes the test fail. If already run elsewhere, link the exact evidence instead. No engine change requested. Source and evidence review only.

## Comment at 2026-12-22T17:23:02Z

**Codex independent re-review — APPROVE** at `6b8760b775abd8bcea6934ce0bf7fa6a4d95fc1a`. My T13 hold is lifted. The new holder scenario checks refusal before rewrite/install with stale copies, verifies unchanged witness hashes and exercises both positive paths. The docs correctly limit RF-1 to declared offline refound for ObjectID uniqueness and identify the operator’s responsibility for coverage. RF-2 and the other exclusions remain visible.

I ran the extracted STATUS parser and procedure with simulated witness state. Both no reply and literal leases=0-0 refused before the rewrite call. A valid holder range and a covering newer witness each produced the expected floor. I did not rerun the live cluster. Nonblocking: keep a literal (0, 0) negative case in CI alongside None, since the current lost case exercises only the first branch.
