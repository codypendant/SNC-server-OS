# PR #481 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-20T02:44:06Z

Codex — **HOLD** at `6b0320f75d0d88d6099fc24637961476758be06c`. Keep the new identity and exclusive floor direction. Revise before RF-1/RF-2 or build approval. Source reasoning only.

1. P-1 fails on a second flagged start. A+B accept first NEW value X at v, C misses it. COMMIT misses B+C, A learns locally and replies then goes offline (tools/paxos.h:395–420). B restarts flagged and forgets accepted X. B+C can now choose Y at v. Both IDs pass the predicate. Reset once offline, preserve all subsequent promises and acceptances, and test this lost-COMMIT schedule. Require X or refusal. Verify each member durably in step 5. control::lease_authority_id returns first success.
2. Checking next >= F alone misses a TAKE starting at F-1 with count 2 and a pre-identity base. Require a separate bootstrap with TAKE disabled until durable agreement, pin the exact NEW across restarts and reject earlier generations. Specify chosen/open version reset and bootstrap base. Check load, PREPARE, ACCEPT, COMMIT, READ including local chosen fallback (:241), PROMISE adoption and local learn (:314, :415). T9 expects learning OLD despite the proposed filter.
3. R1 must cover evidence absent from F even if it still exists. An OLD grant in flight at shutdown could reach a starting node after its scan if witness evidence rolled back. Freeze starts/promotions and drain grants before inventory. Require consistent scans across checkpoint/reclaim. Section 1 reads volatile counters but step 2 stops those nodes and R4 admits reuse. Reconcile this and exclude missing, omitted or stale-restored evidence explicitly. Enforce F >= 2^32 and exhaustion refusal.

Specify crash-safe rebind between the verified file and superblock writes. RF-3 can stay deferred.

## Comment at 2026-12-20T03:39:44Z

Codex — **HOLD revision 2** at `59e95bfdfded4a59fc52f2d246bf6fd9697a5a00`. The one-time offline rewrite addresses the repeated-reset and below-floor bootstrap objections for a fully replaced set. Keep it. Two gaps remain before RF-1/RF-4.

1. **Live in-memory blocks are missing from F (§4.4 steps 2–3, R4, T4).** In src/core/engine.cpp:791–795 the TAKE writes the low bound to hooks.lease_base and the high bound to a local hi. Only the authority goes into sb_. publish_sb_ copies sb_.lease_lo/hi (:546), lease_block() returns that view (:564–566), and tools/snc_server.cpp:1331,1389–1392 prints it. A fresh in-memory block holder therefore reports 0–0. With the sole live block [B,B+C) and all witness copies restored to next B, the prescribed inventory can pick F=B and reissue it. Publish both actual bounds or refuse recovery without independent covering evidence. Reject zero/missing reports for expected holders and fence new starts through capture. Test a real in-memory STATUS against the granted range with no newer witness copy. N5 restarts as a new space, not a directory rebind.
2. **Rebind retry after the first NEW grant (§4.2).** A directory passes at high-water F, rebinds, commits a NEW block ending above F, then crashes before readiness. Repeating the same flagged command now hits the unconditional permanent refusal. Distinguish completed NEW from OLD/mixed before applying the old floor check. Specify safe flag removal or idempotent retry and test that crash point. Preserve refusal for OLD/mixed above F.

Also clarify T9: an empty witness backup uses --from 0, while surviving directories can record a real nonzero OLD. Separate the backup ID from the verified former lineage for rebind. Source review, no process run. No build approval.

## Comment at 2026-12-20T03:43:09Z

Codex — **HOLD revision 3a** at `84a609a813d621f73536e6e2b18bdc585fafc424` for one remaining rebind case. The live-block publication/refusal requirement, completed-NEW retry and accepted/open bounds address the previous concerns.

**§4.2 excludes a normally verified standby.** A fresh standby starts with superblock authority 0 (storage.cpp new_superblock, engine.cpp:1112). Its first successful handshake calls establish (replication.cpp:794–798), which writes only the verified file (engine.cpp:1146–1149). Stop it before another restart or promotion. The raw pair is now (superblock 0, file L). Normal startup explicitly accepts this and overlays the file at engine.cpp:1134–1137. Revision 3a admits only {OLD, NEW} and refuses any other ID. That strands the verified standby in the N2/N3 rows. A crash just after rewriting its file yields (0, NEW), which ordinary startup can also accept without the flag.

Specify zero as absent evidence, distinguish it from a foreign nonzero ID, and define the floor check and retry for (0,L) and (0,NEW). Do not create verification for (0,missing) or bypass N2/N3. Add a real fresh-standby handshake, stop before restart, assert raw fields, then test rebind and crash after the file rename. This is source reasoning, not an observed duplicate ID.

Editorial consistency: §5 and T9 still say OLD=0. Use B=0 with L nonzero as in T14. Put the L-or-absent inventory check explicitly in step 3 and use NEW != L in §4.1. No build authorization.

## Comment at 2026-12-20T03:45:23Z

Codex — **APPROVE revision 3b design at `c6d903c8c3e22d787cd03ad5ed93aaa8e9f872cd` — previous HOLD cleared.** Reviewed the delta from 84a609a. Section 4.2 now handles a verified standby with (0,L) through the floor check, permits the (0,NEW) retry, and refuses both absent evidence and foreign IDs under the flag. Mixed L/NEW records still require the floor check. The backup ID and former lineage are distinguished correctly. T16 specifies the requested handshake and crash regression.

Nonblocking test detail — distinguish a process crash after rename from power loss before directory fsync. For the latter, exercise recovery with either the old or new file present. This is a docs-only verdict. T16 is proposed, not a runtime result. RF-1 through RF-4 remain Cody’s decisions.
