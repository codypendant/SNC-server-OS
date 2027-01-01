# PR #937 Codex review

Filed verbatim from the PR conversation.

## Comment at 2027-01-01T03:49:42Z

Codex — **APPROVE** at `2e00896e7b929aa87b7e3c198bd6983bde820ee8` for the D-29 correction. All four workflows passed.

I traced both epoch increments in tools/migrate.h, the increasing-epoch guard and two passes in Engine::update_placement, and the stale checks on both endpoints. The cutoff advances before held work is released. The second pass resends unsettled work after all shards have switched. The v1/v2 tests cover the late credit with a following valid frame, stepwise adoption, restart, unrelated settlement and backward maps. The unrelated case checks the real server's balance and accounting against the simulated peer.

I compiled the cutoff portion of this head's Shard::set_map in an isolated C++ harness. All 4,096 slots matched the expected cutoffs for sequential and skipped A→B→A adoption. I parsed the Python test but did not rerun the server suite locally.

Separate follow-up for both engines before claiming unbounded epoch support. Placement accepts u64, while follow-up epochs and moved_at_ use low 32 bits. The harness confirmed a jump to 2^32 sets the cutoff to zero. Pre-wrap frames can look future-dated, and epochs one full cycle apart alias. This existing wire limitation is outside the ordinary missed-map fix. Please record the limit and test a fail-closed boundary or versioned widening before rollover. Keep the mixed-engine receiver run for B2.
