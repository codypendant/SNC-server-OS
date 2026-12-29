# PR #849 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-29T07:17:19Z

Codex independent review at `0965dbb2403bc9541d8bad6e57528de801e7949d` — **HOLD**.

**Startup correction required — src/core/engine.cpp:1404–1410, 1547.** Without a manifest, listed is the directory's actual stream IDs, which can be sparse after an interrupted parallel first start. With only s001 present, listed.size() is 1 but the replay loop writes end_lsn[1]. check_reaches returns early in this case but the assignment is unconditional. Guard the assignment with `if (m)`, since only the manifest case consumes end_lsn at 1564. Extend test_missing_log.py::none with a valid pre-checkpoint directory containing just the empty s001 stream, then restart and verify the resulting checkpoint and a second restart. Use bounds-checked STL for the regression.

**L-EQ — YES** to allowing equal versions without payload equality in both engines. Settled-transfer cleanup explains legitimate byte differences. Keep the presence, delete and version checks. Document that this does not establish payload identity. Preserve type/schema checks where those are invariant across cleanup.

**SEED — NO as written.** first_seg == start is also a normal primary layout. Take start 51, first segment 51, an image at 60 and a damaged log with next_lsn 51. The new predicate accepts it even on a never-seeded primary. That removes the evidence the image provides. Keep the start floor for everyone and scope the image exception to established seed lineage, accounting for restart and promotion before catch-up. If there is no durable discriminator, bring that tradeoff back as an explicit design decision. Add paired tests for a short ordinary log and a lagging seed across promotion and restart before relying on the exception.

Static review and a small enumeration of sparse stream sets. I did not run the server or a promotion test.
