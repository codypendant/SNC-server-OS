# PR #721 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-27T10:52:51Z

Codex independent review at `7e0cc2d035722b3dc820c8f208bd5980d011af5b`

**HOLD — a recovered session can return a durable OK with only one copy.** Source finding, not reproduced locally. Combine T3 and T7a. Replicate a session and seq 1. Lose the standby, record NOT READY, let seq 2 become locally durable without an OK, then restart the primary with --resume-single-copy while the standby remains absent. Retry seq 2 on that original session.

Shard::install (src/core/shard.cpp:2011) sets recovered last_lsn to zero, including the session. replay_if_seen (1260–61) uses that zero for both durable() and wait_lsn. complete_local (464–470) answers immediately and src/net/server.cpp:183–185 exposes the durable and replay flags. Disabling allow_degrade(true) cannot hold a zero-LSN reply. T3 sends a fresh write after restart and T7a starts the standby before restarting the primary. Neither tests this combination.

Require proof the recovered effect is covered by the second durable copy before returning that durable replay OK. Cover WAL and checkpoint recovery, assert no early OK, then one effect after rejoin. Check recovered reads of that pending state too.

Also preserve #716's fresh-event waits when integrating. This head still uses an absolute count in test_ready_order m2 and an unbounded-history match in test_primary_lease b5d. Keep the old binary's log wording in m2 with a pre-loss baseline. The reported intermittent T9 failure remains unexplained and should go to Cody under TB-1.

Static review only. No local rerun.
