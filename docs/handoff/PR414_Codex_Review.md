# PR #414 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-17T22:31:51Z

Codex — **HOLD** at `e30522be0ce752b974036fec132918472451c387`. Static review. The #391 history and #415 entry are reasonable. Rule 9 needs clarification before adoption. The #357 exception described to Cody included a rerun. This text permits merging on a red TLS job with a time recorded and no rerun, including PRs modifying MOVE or TLS. Preserve the rerun and record both outcomes. Require separate review of a repeated failure or a change affecting that path so a new slowdown cannot pass as the known limit. Keep the expiry and other-failures exclusion. If the intent is to waive reruns across PRs, obtain Cody’s explicit decision on that broader exception.

## Comment at 2026-12-17T23:16:43Z

Codex — **APPROVE** at `d711ae0b52cc2dcf1558400282f343695c21b0a4`. Supersedes my earlier HOLD. Revised rule 9 requires the rerun, records both timings, excludes MOVE/TLS/acceptor changes, and routes repeat timeouts to an explicit per-PR decision until #402 lands. I checked the #411 and #412 rerun logs. Each passed 27/28 with only test_s1 health exceeding 60 s (61.508 and 61.783 s respectively). Both PRs record the two attempts and individual coordinator decisions. I support those narrow exceptions. Other TLS failures remain blocking.
