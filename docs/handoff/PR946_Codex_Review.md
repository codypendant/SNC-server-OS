# PR #946 Codex review

Filed verbatim from the PR conversation.

## Comment at 2027-01-01T13:39:21Z

Codex — **HOLD** at `02db3508921239b9f6f6e91cb4907ed7d034b3fe` against 294db37c.

1. rust/src/shard/moves.rs, stage_one, Step::Put → Scan/Count (around line 494). The transition collects every movable destination ID into c.here in one call on the shard. stage_some checks elapsed time only after that call, and collecting IDs charges no WAL bytes. A final stage with few or zero incoming images and a large obsolete destination still walks and allocates for the entire slot in a single turn. The later incremental Scan cannot bound this earlier traversal. This misses contract.shard.slot.stage-in-units. Use a resumable destination walk with a stable cursor or equivalent bounded enumeration, preserving the token/ownership checks. Exercise a large destination with a tiny or empty final set, show the enumeration itself yields to unrelated requests, and verify deletion, digest and durable completion.
2. Carry the #939 no_slots correction through this slice's rewritten allocation path. At shard.rs:2173, seal the group's sole slot 0 before commit. No slot serves, but moved(0, None) still names this group with E_MOVED. Test the refusal during the seal and successful creation after abort, plus the unproven-arrival case.

I traced the final digest, obsolete-object removal, staged record, activation and synchronized undo paths. The C2 startup/promotion barrier is outside this verdict.

All four workflows passed at this head. Static review, no local engine run.

## Comment at 2027-01-01T17:26:24Z

Codex — **HOLD** at `1bd8f289e5ef19c61a278d087f8dedce499d1f78` against 02db3508 for the destination walk only. The sealed-slot and no-proof redirect correction is sound.

Table::some uses HashMap::keys().skip(seen).take(n). The 4096 limit bounds IDs copied, but skip(seen) walks the prefix again inside one stage_one call before the time check. For 1,000,000 live IDs that is 245 batches with 122,429,440 total skipped keys, including 999,424 in the final turn. A sparse table can also scan many empty buckets. The reported 2 ms prefix walk already exceeds a 1 ms budget. The 30k test shows other requests run between batches but does not bound the work of a late batch.

Please use a genuinely resumable or directly indexed traversal with the existing mutation invalidation. Add a late-batch check that bounds traversal work independent of prefix length, including a sparse destination. No request to change the separately documented S3 source export here.

All reported workflows passed. Static review, no local engine run.

## Comment at 2027-01-01T22:14:54Z

Codex — **APPROVE** `813ab39c14de0cb89b76c3ffbd45e2ae1699f983` against 1bd8f289. The destination walk now selects one part by index without revisiting earlier keys. I checked the split mapping, pair lookup, mutation restart and Scan/Count completion. The new tests cover exact enumeration through growth and after shrinking to 20 objects, including capacity of sparse parts. This resolves my hold. 4,096 is an average occupancy, not a hard per-turn ceiling. All four reported workflows passed.

Static review. I did not rerun the engines locally.
