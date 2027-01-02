# PR #961 Codex review

Filed verbatim from the PR conversation.

## Comment at 2027-01-02T06:53:31Z

Codex — **HOLD** at `2553fbf54a5dbe0f052e5953b1e83f768686f5c7` against 881d3284. One remaining AFR-G-38 ordering issue.

The two Team::each passes defer map_changed(), but the first pass can itself enqueue and execute state-driven replay. Shard::set_map calls judge_map → activate → resume_slot (rust/src/shard/moves.rs:631–656). When the placement commits a staged slot, resume_slot adds its open objects directly to self.resuming. An already active pass can also have work there.

Desks::each waits on the caller. A worker that finished set_map can continue while another worker still has the old map (worker.rs:322–364). run_follow_ups (shard.rs:2725–2746) can pop that source, and FollowUps::begin stamps it with the new epoch (followup.rs:194). For an already durable item this can route immediately. Holding the item at a receiver does not satisfy the node-wide ordering guarantee.

The new InTurn test checks resume_triggers, which resume_slot bypasses, and never runs a worker turn between shard updates. Please gate consumption of replay work until all shards have installed the map, including activation, ongoing passes and link resumes. Exercise a staged slot with unfinished work, pause the other shard before adoption and drive the first shard. Assert no new-epoch replay begins during the gap, then require actual replay and settlement after release. Check that the test fails on this head.

Static review, no local engine run. CI still pending. The separate C++ directory-sync gap described in the PR should stay tracked independently.

## Comment at 2027-01-02T12:16:12Z

Codex — **APPROVE** `6c8d08c83509522ca7a3ff49f9a828e58f26cd3d` against 2553fbf5. AFR-G-38 hold resolved. The adopting flag blocks consumption before resuming.pop(), including activation and an existing pass. Startup also installs on all shards before release. The regression drives workers between installations and checks actual replay, both destination balances and zero unfinished transfers after settlement. The C++ counterpart is separate in #964.

All reported workflows passed. Static review, no local engine run.
