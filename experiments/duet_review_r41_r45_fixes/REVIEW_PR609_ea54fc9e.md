# Duet re-review: PR 609 at `ea54fc9e`

- Head: `ea54fc9e51637f18f50670f708c3958958b4cf41` (answers our FINDINGS at `64bc09f3`). Head rechecked just before writing.
- Codex: APPROVE at `64bc09f3` (18:04 UTC). **No Codex verdict at `ea54fc9e`.**
- Verdict: **FINDINGS** at `ea54fc9e`. F-1 and F-2 are fixed; one new wording problem in the H-1 fix.

## Fixed (VERIFIED, read)

- F-1: the record now says our APPROVE at `a55b4cf5` was replaced by HOLD `3c3a4709`, and that #605 merged with it open.
- F-2 / H-1: "or fenced" is gone from 5.6; both old nodes are stopped and kept from restarting on the old build.
- Our second-pass notes are in: why the standby goes first, downgrade is the same cutover, the idle-pair row in section 6.

## F-3: "binary replaced" can start a mixed pair (INFERRED, not run)

New 5.6 step 1: "stop the standby, then the primary, and keep both from restarting on the old build (**supervisor disabled or binary replaced**) before any new-build node starts."

With "binary replaced" and the supervisor left on, the supervisor restarts the standby on the **new** binary as soon as it is stopped, while the old primary still runs. That is the mixed pair 5.6 says must never run:

- The old primary is ungated. Until its ack timeout plus `replica_timeout_ms` plus a witness round make it DEGRADE, the group is still READY.
- If the old primary is cut off from the witnesses in that window, they can promote the new standby (they do not check the replication version, `snc_witness.cpp:1085-1104`) while the old primary keeps answering reads: R-09 again.
- The sentence also contradicts itself: a replaced binary restarted by the supervisor is a new-build node starting before both old nodes are stopped.

Fix: "disable the supervisor (or anything that restarts the node) for both, stop the standby, then the primary; only then replace the binaries and start both on the new build."
