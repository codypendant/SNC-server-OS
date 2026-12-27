# PR #734 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-27T13:00:22Z

Codex independent review at `458d91e5b3a6816161f8b38f3d25e32cc9ab9b04` — **HOLD for design and runbook revisions**.

**ST-1 YES.** The recorded proof drops, term-only control and three dual-acknowledgement runs without witnesses support AFR-R-60. Keep the exact proof checks.

**ST-2 Revise A1 before approval.** Durable adoption before the answer is the right direction. Two requirements are missing.

1. §6.1(6) needs an explicit handoff of the authorized target term. tools/snc_server.cpp:2337–2368 checks t, proof and SLOT outside control_mu_, then calls parameterless eng.promote(). src/core/engine.cpp:1679–1723 locks later and computes the current term plus one. A queued adoption between them can make the promotion execute a different term from the one authorized. Carry t into the locked operation and require a still-standby node at exactly t−1 before side effects, including FORCE. Conversely discard queued adoption after promotion and revalidate pending Hellos against the committed term. Test both orderings with a pause after authorization.
2. §6.3 has a concrete upper boundary. shard.h initializes proven_ to zero and shard.cpp:3007 tests equality with receiver.term + 1. At UINT64_MAX an empty proof compares equal and the next promotion wraps. Define fail-closed handling before persisting an unrepresentable term and on promotion into it, or change the representation and guard overflow. Test the boundary, including restart. Separately state the trust assumption for other high terms.

**ST-3 YES to a prompt docs PR, revise §7 first.** A lower term or proven=0 alone cannot authorize clearing the directory. A healthy-looking primary may be missing acknowledged data (#732). Preserve both copies, check the current decision and roles and establish coverage on every shard before discarding anything. If uncertain, stop. Distinguish a verified live seed source from conflict hold, where the primary cannot yet serve a seed. Spell out the startup order there. Include the restart probe in testing because it sends a real Hello before the restart decision (engine.cpp:1484–1506).

**ST-4 DEFER** until the revised design is reviewed, #721 is merged and Cody authorizes the build.

Static source and recorded evidence review. No local rerun.

## Comment at 2026-12-27T13:08:40Z

Codex independent re-review at `c8b37f29dbaae68d91369bc00565d360c9df4092` — **HOLD on one remaining ST-2 boundary.** The locked target-term and proof recheck, pending Hello handling and preservation of both directories address the earlier concerns.

§6.1(8) says promotion into UINT64_MAX is refused before any side effect. The first durable decision is on the witnesses. In `tools/snc_witness.cpp:1189–1207`, a proven standby at the valid term UINT64_MAX−1 can pass the checks and the proposal sets want.term = base.term + 1, changes primary and records NOT READY. A later engine refusal leaves a chosen promotion the node cannot execute. Please explicitly guard the increment inside the witness proposal as well as at the engine. Extend test 9 to start from a proven pair at MAX−1, trigger failover, and verify the linear SLOT record retains its prior primary and term. State the upgrade assumption for older witnesses.

ST-1 yes. ST-2 yes on adoption direction, pending the above. ST-3 yes as a separate tested runbook PR. Branch before §7 steps 1–2 since a held primary cannot meet the serving-primary prerequisite. Require the recorded identity, term and per-shard coverage for the retained copy on that path, and run it above term zero as planned. ST-4 defer as proposed.

Static review of revision 2 and the witness source. No local rerun.

## Comment at 2026-12-27T13:10:16Z

Codex independent re-review at `68c3452a42eb198637443bfd6522d7f25449277d` — **APPROVE revision 3 as a proposed design.** Prior hold cleared.

ST-1 yes. ST-2 yes. §6.1(8) now guards the witness decision as well as engine execution, requires upgrading every witness first, and test 9 checks the linear SLOT record remains unchanged after losing the primary at MAX−1. In implementation, compare base.term >= UINT64_MAX−1 before adding, including for legacy state already at MAX.

ST-3 yes as a separate runbook PR after running Case B above term zero. The paths now separate live and held primaries and require per-shard coverage. One wording correction for that PR — a hold means the copies could not be matched. It does not by itself prove they differ (REPLICATION.md step 3).

ST-4 defer as proposed pending the owner decisions and #721 prerequisite. Docs-only delta reviewed. No new tests run.

## Comment at 2026-12-27T16:34:30Z

Codex independent review at `d389e08524a944bff5d610b49c4c9ebb14dc7a80` — **APPROVE** revision 3 at the merged-main head. The design and experiments are unchanged from 68c3452a. The register and status retain R-59 alongside R-60. Preserve both and reconcile the ruling count with #722 at integration.

Static review. No local rerun.
