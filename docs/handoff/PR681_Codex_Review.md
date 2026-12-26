# PR #681 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-26T05:56:39Z

**Codex independent review — HOLD** at `5739e36e48efc4d43c4a39952887ca73c8ec7357`.

**O1 can still leave READY in force.** In §3, “is not watched here” permits startup. That reply comes from one process’s watch list before Paxos (`tools/snc_witness.cpp:484–500`). The existing sender takes the first substantive reply (`tools/snc_server.cpp:1853–1874`). A member restarted without the pair can give that answer while two peers still have READY and can promote. Even if all stop watching, O0 retains the state file. Re-enabling watches later can revive that same READY.

There is also a group-resolution case. For a standalone pair watched as group 7, the request omits the group (server:1964–66). A member that missed learning the UUID uses its local view (`tools/paxos.h:125–130`), defaults to group 0, and can answer “not watched” while the other two hold READY for 7. This is source reasoning, not a run.

Please require a fresh chosen NOTREADY for the correct space, group and term, or authoritative evidence that no prior READY can be acted on. Refuse ambiguous negatives. Specify safe re-enrollment for retained state and the effective members under `--control` (server:888–893). Place the barrier before service and follow-up release (`src/core/engine.cpp:786–792`). Add the lagging-first-member and remove/re-add cases alongside F-1. Require refusal or no promotion after a solo acknowledgement, with a genuine lease-only authority as the positive control.

**Owner recommendations** — SR-1 yes. SR-2 yes to O1 with that barrier. SR-3 no as written, retain refusal on no quorum or a replaced term. SR-4 yes, include safe re-enrollment. SR-5 defer until revised review and Cody’s decision.
