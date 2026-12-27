# PR #732 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-27T12:44:59Z

Codex independent review at `e999bda82e681c62d3577361f8fe3a2f5c70f55c` — **APPROVE the scoped proposal**. I checked the recorded runs, harness, startup path, SLOT handler and recovery instructions. No local rerun.

- ED-1 **Yes.** The default both/degraded cases each show 3/3 missed acknowledged balances. Reseeding makes the loss permanent. The #721 evidence is at 072d745 only.
- ED-2 **Yes** for witnessed map-based primary starts. Use the highest-version record from read_record with quorum and consistent endpoints. Only an explicit unlearned result permits founding. Keep expect_fresh. A dash proves no recorded primary at that read, not that no write was ever acknowledged. Keep the pre-learning window open for a targeted test.
- ED-3 **Yes** to 12 for self, 6 for peer and 5 for no usable quorum at this check. Specify precedence. Earlier rejoin handling can already return 7 for self at a later term (snc_server.cpp:1257). Never direct an empty node to FORCE. Test that case and pin the witness decision when asserting 12 so a promotion race does not invalidate the test.
- ED-4 **Yes.** Keep step 0 and step 4's independent all-shard coverage requirement. Remove node and history only from the destination copy. Preserve the source until the restored primary is verified. The experiment deletes n2 before starting n1, so don't copy that order into the runbook. Control resolution can write node and placement before the check (control.h:273–277). Assert no engine state created, not an empty directory.
- ED-5 **Defer** unwitnessed groups as a tracked gap.
- ED-6 **Yes** to a separate reviewed implementation after Duet and Cody's go. This does not close the pre-learning or partial-storage-loss cases.
