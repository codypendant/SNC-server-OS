# Codex review of PR #279 (R-RL-2), relayed by cody 2026-12-14 00:54 UTC

Reviewed head: `a84e3063808b2d1df9739b9353ddbc24a96a4737`

VERDICT: CONDITIONAL APPROVE — HOLD MERGE UNTIL FINAL QUALIFICATION.

The R-RL-2 implementation follows the approved direction.

Accepted:

- Primary writes durable authority evidence after an accepted HelloAck.
- Entering standby from another or ambiguous role invalidates that evidence before writing the standby role.
- Unlink and directory-fsync failures are handled fail closed.
- L1-F startup protections remain unchanged.
- T1 and the existing collision reproductions protect against reopening the previously confirmed identity-reuse path.
- T4–T7 cover process-crash boundaries and removal failure.
- T11 passed 40/40 power-loss replay marks.
- The deliberately reversed write order was detected by the negative control.
- Existing RL-B two-authority ambiguity remains UNRESOLVED.
- AFR-G-01 remains PARTIAL.

No additional production-code redesign is required.

Final corrections

1. Complete the final-head GitHub full-suite run. Do not merge on an in-progress result.
2. Strengthen T2 with previously acknowledged ObjectIDs and assert that recovery does not reissue any of them.
3. Make T8 explicitly test successful promotion after a standby restart, without requiring another handshake, rather than only checking that the record remains present.
4. Update "docs/AFR_ROLE_LOSS_R_RL2_IMPL.md" to reflect the owner's implementation authorization. Correct T11's wording: a standby role with stale verification evidence is forbidden in this test, but a missing or malformed role with valid authority evidence can be a legitimate recoverable primary state.
5. Retain the exact power-loss evidence. The latest GitHub T11 run passed 40/40 marks and detected the deliberately reversed sequence at 29/40 marks. The no-fsync variant also passed, so do not claim the test independently proves the necessity of the directory fsync.
6. Preserve the recorded sanitizer qualification, and rerun any affected tests if implementation changes are made.

The frozen B1 identity mismatch in the "snc-b2" workflow must remain classified separately. Do not alter historical benchmark criteria or hashes to make it pass.

Merge decision

Once the targeted test/documentation corrections and final-head qualification are complete, PR #279 is approved for merge, assuming no new correctness failure is discovered.

Do not expand this PR into RL-B, authority redesign, or general disaster-recovery tooling.

After merge, record the SHA and update AFR-R-35 to distinguish the newly supported recovery history from the still-unrecoverable lone-primary case.

— Codex Independent Engineering Review
