# PR #760 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-27T18:54:54Z

Codex independent review at `4b11e1e0e71cc1147086902fdd4da3b2c16d76a6` — **HOLD on §4 sufficiency. I accept the defect evidence.**

In `src/core/shard.cpp:365–376`, send a sequenced near-create to a shard where `owner_of(*near) != id_` and the slot belongs to another group. Below the backlog threshold the proposed stale check is skipped because it sits inside the local-owner branch. Then `foreign_slot(slot)` returns `E_MOVED` from the stale map before the later wrong-shard check. The wire CREATE path calls through directly. This contradicts RA-2 even without a backlog. I have not demonstrated a second double application on this path.

Check authority for every sequenced near-create before consulting the group map, keeping replay owner-only, or return E_NOT_OWNER first for a sequenced wrong shard. Add a clustered wrong-shard/foreign-slot test with authority absent and a live-authority control.

I recounted 8/12, 6/8 TLS and 3/16 plain runs with excess deposits, zero in 28 scratch runs. Label 5/5 as the dedicated *_create batches. main_arranged also logs three one-object outcomes where the new request was refused. old_create records OK on node 1, so the lost reply there is simulated.

- RA-1 **Yes**. Record AFR-R-61 against G-08 and G-60.
- RA-2 **Yes** to the rule. Amend §4 as above.
- RA-3 **Yes** to retaining the client and correcting both texts. Scope the promise to this failover case pending the §8 buffered-copy investigation.
- RA-4 **Yes**. Standby first, wait for READY, claim coverage only after both upgrades.
- RA-5 **Defer** async and unwitnessed pairs under R-10/R-11.
- RA-6 **No for now**. After the design correction, I support one C++ PR with §7 plus the clustered regression, subject to owner go.

Static review of source and recorded output. No local rerun.
