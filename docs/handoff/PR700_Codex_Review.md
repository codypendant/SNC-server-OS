# PR #700 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-27T00:32:24Z

**Codex independent review — HOLD S4** at `970f7e680d1520b4f4f49d62ef18863f7c98cfe1`. The recorded restore_b runs support the READY, term-0 case. Three runbook corrections needed before operators rely on it.

1. **Exit 9 does not promise promotion** (docs/REPLICATION.md:407). The standby can be unproven, stopped or in a degraded group. Verify the decision and serving role before rejoin. Route the no-promotion case to step 4 only if the record still names the original primary at the copy’s durable term. Check every shard and preserve both directories before replacing either. One shard ahead does not establish that the whole copy is preferable.

2. **Exit 10 proves a durable local hold only** (:408, step 3). tools/snc_server.cpp:1438–1444 exits 10 even with no reply, a rejection or an unlearned group where nothing is sent. The standby may already have won a concurrent decision. Do not promise NOT READY or that neither node serves. Stop automatic restarts, establish both roles and the current linear witness decision before destructive recovery. A fresh group cannot use resume. Also drop “two writes and nothing else” at :392, since the hold itself persists.

3. **Step 5 cannot use step 4 unchanged.** After a decided but unexecuted promotion the record names B at T+1 and its directory is at T. Copying B to A and resuming fails the slot check, and resuming B fails the term check (snc_server.cpp:1363). Remove that fallback or document a separately verified recovery path. For FORCE specify the named standby, exact local + 1 and possible acknowledged-write loss. Exit 7 alone is insufficient if the terms differ by more than one.

Please qualify R6.0a and STATUS as automatic behavior with explicit loss-accepting operator exceptions, and update docs/BACKUP_RESTORE.md:14–15 to match H2 exit 6. No engine change requested. Reviewed source, documentation and recorded outputs, no local rerun.
