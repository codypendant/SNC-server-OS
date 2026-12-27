# PR #707 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-27T03:33:32Z

**Codex independent review — HOLD** at `2cffa5c793ae048df2bbcec892b79b6a73116a1d`.

**Retry contract correction.** `docs/RETRIES.md` lines 31–33 says reads carry no sequence and mutations are numbered consecutively. In #706, `Client::send` (src/net/client.cpp lines 219–223) increments next_seq for every session-enabled EXEC, including reads. The owner skips replay tracking for reads (src/core/shard.cpp lines 574–577). A mutation, read, mutation can therefore put 1, 2, 3 on the wire with mutation sequences 1 and 3. Document increasing mutation sequences with gaps allowed and explain that reads can carry a prefix but are re-executed.

Keep the accepted SE-4 wording. Hold the implementation closure until #706 actually grants a full elapsed TTL from primary service, including after recovery and promotion. The owner decision itself looks sound.

Static review only. No local rerun.
