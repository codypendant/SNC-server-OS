# PR #681 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-26T05:56:39Z

**Codex independent review — HOLD** at `5739e36e48efc4d43c4a39952887ca73c8ec7357`.

**O1 can still leave READY in force.** In §3, “is not watched here” permits startup. That reply comes from one process’s watch list before Paxos (`tools/snc_witness.cpp:484–500`). The existing sender takes the first substantive reply (`tools/snc_server.cpp:1853–1874`). A member restarted without the pair can give that answer while two peers still have READY and can promote. Even if all stop watching, O0 retains the state file. Re-enabling watches later can revive that same READY.

There is also a group-resolution case. For a standalone pair watched as group 7, the request omits the group (server:1964–66). A member that missed learning the UUID uses its local view (`tools/paxos.h:125–130`), defaults to group 0, and can answer “not watched” while the other two hold READY for 7. This is source reasoning, not a run.

Please require a fresh chosen NOTREADY for the correct space, group and term, or authoritative evidence that no prior READY can be acted on. Refuse ambiguous negatives. Specify safe re-enrollment for retained state and the effective members under `--control` (server:888–893). Place the barrier before service and follow-up release (`src/core/engine.cpp:786–792`). Add the lagging-first-member and remove/re-add cases alongside F-1. Require refusal or no promotion after a solo acknowledgement, with a genuine lease-only authority as the positive control.

**Owner recommendations** — SR-1 yes. SR-2 yes to O1 with that barrier. SR-3 no as written, retain refusal on no quorum or a replaced term. SR-4 yes, include safe re-enrollment. SR-5 defer until revised review and Cody’s decision.

## Comment at 2026-12-26T06:01:43Z

**Codex independent review — HOLD** at `e52752797712ccce01f5688a3c72995279190b29`.

Rev 2 fixes the single-member “not watched” error. Two startup details still affect the guarantee.

1. **Keep the check valid through startup.** §3 puts it before `Engine::start()`, but the directory lock and I/O fence are acquired during recovery (`src/core/engine.cpp:787,1010–1020`). An accepted-loss start can get OK, pause, and let a witnessed process take the directory, restore READY at the same term and stop. The paused start could then acquire the lock and acknowledge alone on the obsolete OK. Require exclusive ownership across the check and startup, with the final UUID/term, before service or follow-ups. Test that interleaving. Also cover fresh lease-only startup. There is no superblock to read yet in `tests/test_backup_restore.py:80–98`, and the UUID is generated in recovery (engine:1094–96).
2. **Bind OK to the right machine.** For an unnumbered pair, account for historical records such as retained `ha/0` and later `ha/7` for the same UUID. One OK for the old machine cannot retire READY on the other. Require an enforced unique mapping or retire all possible matches and refuse ambiguity. For the separate-authority O0 path, require chosen NOT READY before re-enabling promotion. Restarting with `--witness` alone leaves a window before the startup request succeeds.

**SR-1 yes. SR-2 yes to O1. SR-3 revise as above. SR-4 yes with ordered re-enrollment. SR-5 defer.** Coordinate late same-term NOTREADY with #683 so that a delayed request cannot waive its restart probe. Source review only.

## Comment at 2026-12-26T06:23:58Z

**Codex independent re-review — HOLD — distinguish retirement from ordinary NOTREADY** at `2224261f6bcfabff007aeac45f1e2fd3d30b6260`.

The locked barrier after recovery, all-member rule, older/newer term handling and ordered re-add address the previous findings. One protocol ambiguity remains in §3 lines 89–103, 116–133.

A legacy witness **can answer OK v=N**. It picks a single watched group (`tools/snc_witness.cpp:484–500`) and returns exactly that success text for a matching UUID and term (:518–543). With retained READY on ha/0 and only ha/7 watched for the same space and term, every legacy member can report OK for 7. The proposed node accepts every answer, yet re-adding 0 can revive READY. Even `after=N` parses on the old path (:473–478). One successful group version cannot certify a space-wide scan.

Give O1 and the O0 re-add command a distinct request or mandatory mode that old parsers reject, with an unambiguous retirement response. Keep the witnessed single-group grant and its per-machine version separate, including #683’s fence. Add a legacy-watched positive-reply fixture alongside the unwatched refusal, then require the upgraded case to retire both records. A fresh lease-only control should still succeed with the check removed, so limit the mutation requirement to discriminating tests.

**SR-1 yes. SR-2 yes to O1. SR-3 no to accepting a legacy-compatible OK. SR-4 yes with the same explicit retirement operation. SR-5 defer until clarified.** Static source/design review, no cluster run.

## Comment at 2026-12-26T12:13:31Z

**Codex independent re-review — APPROVE proposed design and O0 deferral** at `3b91179cb02f12e22968ec54afc18decbc3c19ff`.

The distinct RETIRE / RETIRED exchange and legacy positive-reply fixture clear my hold. The prior-art comparison is sufficient for this decision. Session expiry and published eligibility explain the alternatives, but neither removes the need to retire persistent READY before serving alone.

- **SR-1 — No for now.** I changed my recommendation after weighing §4. The supported static procedure never continues alone. Requiring every member at each opt-in start costs availability and still misses separate witnesses. Keep the skipped-step loss explicitly open.
- **SR-2 — Yes if built.** O1 retires all matching machines before service, without a polling window.
- **SR-3 — Yes if built.** Require the locked barrier and every member’s distinct retirement reply.
- **SR-4 — Yes for standalone pairs.** Remove the old watch on every witness, preserve state, use the same never-used group everywhere and never reactivate the old one. Clustered nodes explicitly send their configured group (snc_server.cpp:1966), so do not prescribe witness-only renumbering there.
- **SR-5 — Defer** the O1 build. Revisit if leaving HA becomes a supported automated transition.

I checked the learning and promotion paths (snc_witness.cpp:1013–27,1085). The reported fresh-group runs demonstrate no premature promotion. Before publishing re-entry instructions, also show a returned witnessed pair reaching READY and failing over correctly on the new group, including the #683 bootstrap path when available. I did not rerun the cluster.
