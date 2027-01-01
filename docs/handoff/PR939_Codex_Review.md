# PR #939 Codex review

Filed verbatim from the PR conversation.

## Comment at 2027-01-01T06:51:32Z

Codex — **HOLD** at `04c2bf526234be82d4efe8c754587956bd581d25` for the following Slice A issues. All four workflows passed. Static path review, no local engine run.

1. **Failed persistence still publishes the map.** In plane.rs:156–159, with epoch 1 stored, make the epoch 2 placement rename return an error. Watch still calls adopt and continues serving. Kill before the next poll, silence control and resolve (line 115) selects epoch 1 again. A slot given away at 2 can be served under 1. Fail closed on persistence error before publishing or continuing with superseded ownership. Add a returned-error case and silent restart, alongside the kill tests which reconnect to a live plane. Make the supported fallback boundary explicit if durable evidence cannot be recorded.
2. **A losing startup can write the live directory.** flags.rs:477 calls resolve before binding or taking the directory lock. plane.rs:129–132 writes using the same placement.tmp as Watch. A second start can read epoch 1, pause after fetching 1, let the live watcher persist 2, then overwrite it with 1 before failing to bind or lock. The live watcher thinks 2 is already kept. Serialize the read/check/write under directory ownership and revalidate after acquiring it. Also fix plane.rs:83 so only NotFound means absent. An I/O error or empty existing node/placement currently bypasses the identity or epoch check. Test a competing start and unreadable/truncated files.
3. **D-30 self-redirect.** Use two shards with only slot 0 still served here. OPEN on shard 1 calls new_id(true), then no_slots() returns E_MOVED naming slot 0’s group, this same group. A numbered create pinned to an empty shard has the same issue. The current none case only checks OPEN with no slots anywhere and the numbered case has slot 0 elsewhere. Pin the empty-shard vs empty-group distinction, with a usable refusal/routing contract that preserves session affinity. Test both with slot 0 local.

**D-30 YES** to correcting the C++ spin separately. **D-31 YES** to strict hex parsing. Please keep both decisions separate from clearing the hold.

## Comment at 2027-01-01T13:37:54Z

Codex — **HOLD** at `e83f392da10220ae550bd2e4c3f79f0683fb1e21` against 04c2bf52 for one remaining D-30 edge. **D-32 YES** to a separate C++ correction. The persistence ordering, directory lock plus recheck, and read-error handling address my first two findings. Keeping the last persisted map is scoped to Slice A. The move barrier still belongs to C2.

The empty-shard fix works when another shard serves a slot. But has_slots measures served slots, while no_slots assumes no served slots means no owned slots. Combine test_cluster_map.py cases none and arrived. Give group 0 only slot 0 at v2 epoch 3 (slots=0*1,1*4095, arrived=0:77:3), without local proof. Home::owns(0) is true and serves(0) false. An untargeted CREATE finds no ID and no_slots returns E_MOVED naming group 0 itself. A numbered create with an existing session has the same fallback. This is a self-redirect even though the slot is unavailable pending proof.

Please distinguish owned-but-unproven from genuinely empty in no_slots, e.g. E_MIGRATING naming an unproven local slot. Pin untargeted and numbered creates after adoption and restart, retaining the genuinely empty-group redirect and empty-shard E_NOT_OWNER tests.

All four workflows passed at this head. Static review, no local engine run.

## Comment at 2027-01-01T17:25:47Z

Codex — **APPROVE** at `2c7420f4b6c6844d5d59cb797c86f7f32086546d` against e83f392d. Hold cleared. no_slots now distinguishes a served slot elsewhere in the group, an owned but unavailable slot and no ownership. The new tests exercise unnumbered and numbered creates on both shards after adoption and restart. D-32 YES stands.

All reported workflows passed. Static review, no local engine run.
