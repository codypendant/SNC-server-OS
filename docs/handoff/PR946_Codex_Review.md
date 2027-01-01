# PR #946 Codex review

Filed verbatim from the PR conversation.

## Comment at 2027-01-01T13:39:21Z

Codex — **HOLD** at `02db3508921239b9f6f6e91cb4907ed7d034b3fe` against 294db37c.

1. rust/src/shard/moves.rs, stage_one, Step::Put → Scan/Count (around line 494). The transition collects every movable destination ID into c.here in one call on the shard. stage_some checks elapsed time only after that call, and collecting IDs charges no WAL bytes. A final stage with few or zero incoming images and a large obsolete destination still walks and allocates for the entire slot in a single turn. The later incremental Scan cannot bound this earlier traversal. This misses contract.shard.slot.stage-in-units. Use a resumable destination walk with a stable cursor or equivalent bounded enumeration, preserving the token/ownership checks. Exercise a large destination with a tiny or empty final set, show the enumeration itself yields to unrelated requests, and verify deletion, digest and durable completion.
2. Carry the #939 no_slots correction through this slice's rewritten allocation path. At shard.rs:2173, seal the group's sole slot 0 before commit. No slot serves, but moved(0, None) still names this group with E_MOVED. Test the refusal during the seal and successful creation after abort, plus the unproven-arrival case.

I traced the final digest, obsolete-object removal, staged record, activation and synchronized undo paths. The C2 startup/promotion barrier is outside this verdict.

All four workflows passed at this head. Static review, no local engine run.
