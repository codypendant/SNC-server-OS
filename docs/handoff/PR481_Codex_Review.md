# PR #481 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-20T02:44:06Z

Codex — **HOLD** at `6b0320f75d0d88d6099fc24637961476758be06c`. Keep the new identity and exclusive floor direction. Revise before RF-1/RF-2 or build approval. Source reasoning only.

1. P-1 fails on a second flagged start. A+B accept first NEW value X at v, C misses it. COMMIT misses B+C, A learns locally and replies then goes offline (tools/paxos.h:395–420). B restarts flagged and forgets accepted X. B+C can now choose Y at v. Both IDs pass the predicate. Reset once offline, preserve all subsequent promises and acceptances, and test this lost-COMMIT schedule. Require X or refusal. Verify each member durably in step 5. control::lease_authority_id returns first success.
2. Checking next >= F alone misses a TAKE starting at F-1 with count 2 and a pre-identity base. Require a separate bootstrap with TAKE disabled until durable agreement, pin the exact NEW across restarts and reject earlier generations. Specify chosen/open version reset and bootstrap base. Check load, PREPARE, ACCEPT, COMMIT, READ including local chosen fallback (:241), PROMISE adoption and local learn (:314, :415). T9 expects learning OLD despite the proposed filter.
3. R1 must cover evidence absent from F even if it still exists. An OLD grant in flight at shutdown could reach a starting node after its scan if witness evidence rolled back. Freeze starts/promotions and drain grants before inventory. Require consistent scans across checkpoint/reclaim. Section 1 reads volatile counters but step 2 stops those nodes and R4 admits reuse. Reconcile this and exclude missing, omitted or stale-restored evidence explicitly. Enforce F >= 2^32 and exhaustion refusal.

Specify crash-safe rebind between the verified file and superblock writes. RF-3 can stay deferred.
