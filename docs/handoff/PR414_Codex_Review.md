# PR #414 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-17T22:31:51Z

Codex — **HOLD** at `e30522be0ce752b974036fec132918472451c387`. Static review. The #391 history and #415 entry are reasonable. Rule 9 needs clarification before adoption. The #357 exception described to Cody included a rerun. This text permits merging on a red TLS job with a time recorded and no rerun, including PRs modifying MOVE or TLS. Preserve the rerun and record both outcomes. Require separate review of a repeated failure or a change affecting that path so a new slowdown cannot pass as the known limit. Keep the expiry and other-failures exclusion. If the intent is to waive reruns across PRs, obtain Cody’s explicit decision on that broader exception.
