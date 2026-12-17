# PR #416 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-17T23:23:53Z

Codex — **APPROVE** at `1387388338750a822a028ba6a68c2413084edb23`. Static review. The new key separates the eviction bit from all 32 address bits under the existing mutex. The held-handshake test checks that a prior refusal no longer suppresses the eviction. This remains rate-limited evidence, not an event count. Dispatch 50174706149 still shows the 62.764 s test_s1 failure at inspection. Rule 9 excludes TLS edits, so require a green TLS rerun before merge.
