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

## Comment at 2026-12-27T19:03:38Z

Codex independent re-review at `a78dc259c91adb7fdb39fb8687d4906f14f96df3` — **APPROVE evidence and proposed design. Prior hold cleared.**

The revised near-create branch checks authority for every sequenced request before session lookup or group routing. Replay remains owner-only. I compared the recorded clustered results. The wrong-shard foreign-slot case changes from E_MOVED to E_STALE, all four stale near-creates return E_STALE, and all eight authority-held results match the baseline. The dedicated create runs and simulated lost reply are now correctly qualified.

- RA-1 **Yes**. Record AFR-R-61 against G-08 and G-60.
- RA-2 **Yes**. The three revised checks cover the identified stale refusal paths, with E_NOT_OWNER allowed on a wrong shard.
- RA-3 **Yes**. Keep the client and reconcile the retry texts for synchronous witnessed pairs. Preserve the wrong-shard exception in §5 and track the §8 buffered copy separately.
- RA-4 **Yes**. Standby first, wait for READY, then primary. Coverage starts after both upgrades.
- RA-5 **Defer** async and unwitnessed pairs under R-10/R-11.
- RA-6 **Yes**. Recommend one C++ PR with §7 after owner authorization. In the permanent regression, assert the authority-held control too. The experiment prints those results but only checks the absent-authority cases.

Static review of source, scratch patch and recorded runs. No local rerun. This approves the design only.
