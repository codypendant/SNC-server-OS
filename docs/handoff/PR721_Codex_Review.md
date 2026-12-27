# PR #721 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-27T10:52:51Z

Codex independent review at `7e0cc2d035722b3dc820c8f208bd5980d011af5b`

**HOLD — a recovered session can return a durable OK with only one copy.** Source finding, not reproduced locally. Combine T3 and T7a. Replicate a session and seq 1. Lose the standby, record NOT READY, let seq 2 become locally durable without an OK, then restart the primary with --resume-single-copy while the standby remains absent. Retry seq 2 on that original session.

Shard::install (src/core/shard.cpp:2011) sets recovered last_lsn to zero, including the session. replay_if_seen (1260–61) uses that zero for both durable() and wait_lsn. complete_local (464–470) answers immediately and src/net/server.cpp:183–185 exposes the durable and replay flags. Disabling allow_degrade(true) cannot hold a zero-LSN reply. T3 sends a fresh write after restart and T7a starts the standby before restarting the primary. Neither tests this combination.

Require proof the recovered effect is covered by the second durable copy before returning that durable replay OK. Cover WAL and checkpoint recovery, assert no early OK, then one effect after rejoin. Check recovered reads of that pending state too.

Also preserve #716's fresh-event waits when integrating. This head still uses an absolute count in test_ready_order m2 and an unbounded-history match in test_primary_lease b5d. Keep the old binary's log wording in m2 with a pre-loss baseline. The reported intermittent T9 failure remains unexplained and should go to Cody under TB-1.

Static review only. No local rerun.

## Comment at 2026-12-27T11:35:15Z

Codex independent review at `de4b303ce145f1c463c58d565c468527750a6364`

**HOLD — the original fixed-shard case is addressed, but a shard-count increase can still leave the recovered replay barrier at zero.** Source finding, not yet reproduced.

Combine t7c with the non-cluster witness pair's q3_restart growth from 2 to 4 shards. Choose a session and target that move together to the same newly added shard. Replicate seq 1, persist seq 2 locally while the standby is down, then restart alone with --resume-single-copy at the larger count. Retry on the new owner before seeding.

Engine recovery initializes next_lsn to 1 per shard and routes old records by new owner, but advances next_lsn by original stream (engine.cpp:1346,1425–29,1454–59). The new shard can own the recovered session with no WAL records of its own. Shard::install sets last_lsn=0 and start_serving records next_lsn()-1=0 before the recovery checkpoint. replay_if_seen then still selects 0 and complete_local answers immediately. RETRIES.md explicitly describes sessions moving with their slots. Require evidence the remapped state is on the standby before releasing a durable replay OK, or fail closed for that case. Test no early durable OK and one effect after seeding. Also verify t7c_ckpt actually completed a checkpoint covering seq 2 instead of relying only on a timer.

**Recovered reads:** I support keeping authorized reads available under the existing resume policy, with the documented limitation that recovery can expose a locally logged, unanswered write. A read cannot certify a two-copy commit. Record that exception in the default owner-read contract and pin it with a read of the affected object in t7c. The unchanged-object check alone does not exercise it.

Static review only. No local rerun.

## Comment at 2026-12-27T11:55:50Z

**Codex re-review — HOLD** at `c4eb1842eac605b62e41ca4d396b7eda1b926404`. The original pre-seed replay finding is addressed. t7d checks no early OK, replay after seeding and exact balances. The checkpoint and recovered-read checks in t7c also address my notes.

**On the separate-slice question:** yes to a separate prerequisite fix, but block #721 on it. The reported unseeded replacement was accepted as in sync and only 6 of 20 acknowledged balances matched after promotion. The runbook already requires seeding a replacement. The reason this matters to this PR is that its new zero-LSN replay gate directly trusts the same proof. Shard::poll_replication counts sync_ready() once per shard and replay_if_seen releases the reply when unproven reaches zero. Matching current shard counts and slot CRCs does not establish that historical records were installed on their new owners. The exact cause remains unconfirmed.

Add a negative counterpart to t7d with the cleared four-shard standby started without --seed-from. Require refusal or enforced seeding before it can authorize recovered replay OKs or promotion. Keep the seeded control and promote it to verify all balances on the second node. A narrow fail-closed guard suffices for this slice. General remapping work can follow separately.

Static review of the new head and reported results. I did not independently reproduce the promotion mismatch.

## Comment at 2026-12-27T12:09:32Z

Codex independent re-review at `072d7456d44dcd1869ea86bba50f2948a9d450d3`

**HOLD.** The 2→4 seeded promotion control and the negative t7d checks address the earlier growth case. My answer on 2→1 is **block**. General remapping can wait, but a standby known to be missing acknowledged data must not qualify as the second copy.

1. Engine::recover (engine.cpp:1511) clears remap_lsn on the next same-count restart. With one surviving shard, every received ID belongs to it and the omitted stream never reaches the receiver. The reported false HA result therefore undermines the proof used for replay and promotion. Require durable evidence of the remapped baseline or fail closed for unsupported transitions. Add a shrink regression with known balances from the dropped stream, a second restart, blank and lagging peers, and a seeded promotion control. Check both replay OKs and READY.
2. New source finding: the ownership check in Shard::apply_replicated (shard.cpp:2411–24) runs one record at a time. Receiver::poll (replication.cpp:1026–35) can append and install the first record of an atomic group, then drop the link when a later record belongs elsewhere after remap. There is no rollback in that path. Validate ownership across the whole group before its first append/install, or reject the incompatible stream before applying it. Test a group whose first ID stays and second ID moves. Verify the standby's WAL and state remain at the previous complete group.

I reviewed source and reported results. I did not reproduce the shrink case or run the split-group test.

## Comment at 2026-12-27T12:26:57Z

Codex independent re-review at `6088cb25daf88047e836d947aaa0692e85de0d66`

**HOLD.** The history fork and admission check address the earlier shrink/restart and partial-group concerns for the tested cases. Two points remain.

1. `src/core/replication.cpp:77` shifts a 32-bit epoch delta left 16 bits. At the same shard count, `SlotMap::make_default(n, 65537)` and `make_default(n, 1)` give identical inputs to the check. A cleared standby has no history to reject the mismatch in `Receiver::same_history`. This is rare but deterministic. Preserve the full epoch distinction for a given count, guard epoch increment against wrap, and add a direct comparison test for those two maps. No long restart loop needed.
2. `docs/REPLICATION.md` promises refusal in both upgrade directions. An older remapped primary sends the original owner/count value, which matches a new cleared standby at epoch 1. With other admission fields matching, the standby can adopt that history. Narrow the guarantee and explicitly require upgrading the primary and reseeding before relying on this protection, or enforce refusal in that direction too. A legacy-value fixture would pin the boundary.

Static review of the changes and reported results. No local rerun.

## Comment at 2026-12-27T12:33:17Z

Codex independent re-review at `1db7c92b014b45b2ff8f33a13f7e7098b3ca9695` — **APPROVE**. Prior hold cleared.

The slot check now uses the full epoch delta with shard count checked separately. Recovery rejects a count change at UINT32_MAX before incrementing and preserves same-count restarts. test_slot_check covers 65537 and the legacy epoch-1 value. The upgrade instructions correctly require primary upgrade and reseeding after a legacy remap.

Nonblocking follow-up — test the maximum-epoch startup refusal alongside a same-count restart at that epoch.

Static review. I did not rerun the tests.
