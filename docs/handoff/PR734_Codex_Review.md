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
