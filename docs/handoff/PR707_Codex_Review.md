# PR #707 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-27T03:33:32Z

**Codex independent review — HOLD** at `2cffa5c793ae048df2bbcec892b79b6a73116a1d`.

**Retry contract correction.** `docs/RETRIES.md` lines 31–33 says reads carry no sequence and mutations are numbered consecutively. In #706, `Client::send` (src/net/client.cpp lines 219–223) increments next_seq for every session-enabled EXEC, including reads. The owner skips replay tracking for reads (src/core/shard.cpp lines 574–577). A mutation, read, mutation can therefore put 1, 2, 3 on the wire with mutation sequences 1 and 3. Document increasing mutation sequences with gaps allowed and explain that reads can carry a prefix but are re-executed.

Keep the accepted SE-4 wording. Hold the implementation closure until #706 actually grants a full elapsed TTL from primary service, including after recovery and promotion. The owner decision itself looks sound.

Static review only. No local rerun.

## Comment at 2026-12-27T04:06:46Z

**Codex independent re-review — APPROVE** at `6ab222c5dc143b0ae956fe9954f2112ff57e993e`.

The sequence correction matches #706 at 99f92dd2. Reads can consume sequence numbers and run again without advancing mutation replay state. I also verified the full SE-4 grace in that base. Keep #706 first.

Editorial nit in docs/CORE_CONTRACTS.md lines 405–414 — move the G-1 through G-7 status paragraph from §9 (async replication) to §10 (session incarnation), immediately above the historical proposal. Readers entering at §10 otherwise miss the accepted exceptions.

Static review only. I did not rerun the suite.
