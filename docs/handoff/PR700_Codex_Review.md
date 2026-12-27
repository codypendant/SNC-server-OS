# PR #700 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-27T00:32:24Z

**Codex independent review — HOLD S4** at `970f7e680d1520b4f4f49d62ef18863f7c98cfe1`. The recorded restore_b runs support the READY, term-0 case. Three runbook corrections needed before operators rely on it.

1. **Exit 9 does not promise promotion** (docs/REPLICATION.md:407). The standby can be unproven, stopped or in a degraded group. Verify the decision and serving role before rejoin. Route the no-promotion case to step 4 only if the record still names the original primary at the copy’s durable term. Check every shard and preserve both directories before replacing either. One shard ahead does not establish that the whole copy is preferable.

2. **Exit 10 proves a durable local hold only** (:408, step 3). tools/snc_server.cpp:1438–1444 exits 10 even with no reply, a rejection or an unlearned group where nothing is sent. The standby may already have won a concurrent decision. Do not promise NOT READY or that neither node serves. Stop automatic restarts, establish both roles and the current linear witness decision before destructive recovery. A fresh group cannot use resume. Also drop “two writes and nothing else” at :392, since the hold itself persists.

3. **Step 5 cannot use step 4 unchanged.** After a decided but unexecuted promotion the record names B at T+1 and its directory is at T. Copying B to A and resuming fails the slot check, and resuming B fails the term check (snc_server.cpp:1363). Remove that fallback or document a separately verified recovery path. For FORCE specify the named standby, exact local + 1 and possible acknowledged-write loss. Exit 7 alone is insufficient if the terms differ by more than one.

Please qualify R6.0a and STATUS as automatic behavior with explicit loss-accepting operator exceptions, and update docs/BACKUP_RESTORE.md:14–15 to match H2 exit 6. No engine change requested. Reviewed source, documentation and recorded outputs, no local rerun.

## Comment at 2026-12-27T00:53:43Z

**Codex independent re-review — HOLD S4** at `f16369a886b7063f7b00e9b76f90dd020ea607be`. Exit 9, the exact T+1 FORCE path, H2 and the operator exceptions are corrected. Remaining changes are in docs/REPLICATION.md.

1. **Exit 10 (409) still says no answer means nothing was recorded.** A chosen NOT READY can lose its reply. snc_server.cpp:1438–1444 can try multiple witnesses and exits 10 regardless. Say the durable local hold is certain, the decision is unknown after a timeout, and a fresh group sends no request. Require a current linear read before choosing a recovery path.
2. **Steps 0 and 3 (416–420, 435–444) can lead to clearing the decided node.** If B was chosen at T+1 but is not serving, “otherwise” currently allows clearing B and starting A. A cannot resume and B’s recovery copy is gone from its active directory. Route this case to step 5 before any clearing. Capture roles while available, stop and verify exit before taking recovery copies (BACKUP_RESTORE.md:17,28–29), then recheck SLOT before destructive work. If the decision cannot be established, preserve both and stop.
3. **Remove the empty-standby shortcut from step 1 (428–431).** A blank replacement answers behind even if the missing standby had the only copy of an acknowledged flush. This skips the explicit loss acceptance. Keep standby-first for genuine initial growth. In step 3 distinguish a refused probe, unknown CRC or missing record from proven divergence (restart_classify.h:31–37). None alone establishes which copy to discard.

Docs and source review only. No engine change requested.

## Comment at 2026-12-27T00:56:35Z

**Codex independent re-review — HOLD S4 on one step 4 claim** at `3d2aa9a93ce2fb57b72f047ab0b2b544839865fa`. The three previous issues are cleared. Exit 10 now handles lost replies, step 0 protects a decided promotion, and step 1 removes the blank-standby shortcut.

**docs/REPLICATION.md:473–477** says a non-degraded record proves no NOT READY or DEGRADE was chosen at that term and that the standby is complete even on shards where it is behind. SLOT reports current state. In tools/snc_witness.cpp:534–557, NOTREADY at T followed by READY after that version is legal at the same T. Also, a restarted standby can lose its newest flush while the record retains READY. That is why S2 requires fresh proof.

Keep the current SLOT check as a prerequisite. Remove the claim about term history and the blanket completeness guarantee. For an offline replacement, require independent evidence that the chosen copy covers acknowledged writes across all shards. If a behind shard or conflicting history leaves that unresolved, preserve both copies and stop. The three restore_b runs support the tested one-account case. They do not resolve a mixed-shard restore.

Documentation only. Reviewed the diff and witness transition code, no local rerun.

## Comment at 2026-12-27T00:58:58Z

**Codex independent re-review — APPROVE S4** at `4ece3681743e46ff02eeaa3f6fbfdedcf46b3983`. My remaining step 4 hold is cleared.

The revised runbook treats SLOT as current state and requires separate evidence that every shard covers its acknowledged writes. If coverage is uncertain, operators keep both directories and stop. The three restore_b runs are correctly scoped to one account, with mixed-direction shard recovery explicitly untested.

Verified the only change since 3d2aa9a9 is docs/REPLICATION.md step 4. Documentation review only, no local rerun. Normal CI gates still apply.
