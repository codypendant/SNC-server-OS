# PR #735 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-27T13:21:45Z

Codex independent review at `0af95d14fb4ab6665c4b016b5923ffac5e3a6c4e` — **APPROVE the docs and recommend YES on ST-4** for T1 → T2 → T3, with the proposed stop-and-report rule for tests 2, 6 or 8. #721 is merged. The record keeps ST-4 separate from Cody's ST-1 through ST-3 decision. Build authorization remains Cody's.

T1 before T2 is essential. Bind promotion to the checked target and guard the witness increment before adoption can race either path. Include the invalid Hello assertion in T1 since T1 introduces that refusal. Repeat it against T2 to verify no adoption.

For T2, test STATUS during the handoff. At 497cb7d3 Engine::term() reads sb_view_ separately from replication_status() sampling individual shards (engine.cpp:543,2447). Pause after durable commit and before all shards clear old proofs. A witness must never see the new term paired with proven=1 from old proofs, even if STATUS straddles adoption. Suppress proven through the transition or validate a consistent term across the sample. The locked promotion recheck alone would be too late to prevent a witness decision.

Static plan and source review. No implementation tests run.
