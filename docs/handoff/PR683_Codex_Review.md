# PR #683 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-26T06:00:27Z

**Codex independent review — HOLD** at `a67fb345bff6216c39db12a32c871150e5008c8e`.

The owner record matches my #674 recommendations. I support Y1 with R1. **BP-1 defer build. BP-2 yes, omit the acknowledged-LSN field** since the newest acknowledgement remains ambiguous. **BP-3 yes to witness-directed rejoin**, subject to the rules below.

**1. A delayed NOTREADY can defeat Y1.** W0 queues a NOTREADY. The caller times out, W1 processes the retry, then READY, and both replicas persist X before the client gets success. The primary loses only its newest flush and restarts. Its probe sees X ahead and yields. Before promotion W0 completes the original request at the same term. The next linear read correctly returns degraded, so §4 and design §5 step 1 let the primary skip the probe and resume without X. No solo acknowledgement or second storage fault is needed.

See `docs/SYNC_READINESS.md:367–372,436–445`, `tools/paxos.h:338–351` and `tools/snc_witness.cpp:493–542`. I compiled the head’s witness transition lambda in isolation. It accepted NOTREADY v2 → READY v3 → same-term NOTREADY v4. The cluster schedule is inferred. Require stale requests to be fenced or ambiguous degraded restarts to wait for safe reconciliation. Test release **before the first read** and **between yield and retry**. Remembering a yield alone misses the first case.

**2. Define who the record names.** The record stores slot 0/1 (`snc_witness.cpp:119–130`). The reference pair shares a UUID and supplies no member indices (`tests/test_health.py:380–419`). Specify stable slot binding across role reversal. Refuse ambiguous identity. Check `ha-hold` before any rejoin rename. For witnessed promotion require the actual decision for this group, UUID, node and exactly local T+1 at execution. FORCE waives proof alone (`engine.cpp:1678,1724`). Test same-term and skipped-term refusal, and T13 through operator recovery.

**3. Bound the cutover claim.** Refusing a mixed handshake does not revoke inherited READY. Include retained READY and a decided but unexecuted promotion in T5/T11. Specify how S2 stays safe before S3 supplies Y1. Scope P6a to standby promotion so §4.2’s sole-copy re-promotion, which imports P2–P7, stays unchanged.

## Comment at 2026-12-26T06:02:30Z

**Codex independent review — HOLD — rev 2** at `538e4ae0d071ae6fe9f37f90f66c86fbb09909f5`.

The new fence handles my old-base example. The slot binding, execution-time decision check, pre-rename hold check, and coordinated release address the other main points.

**Remaining blocker — a delayed request can name the current READY.** At READY v3, X is acknowledged on both nodes. A later replication stall triggers NOTREADY `after=3` (the existing blocked path is `tools/snc_server.cpp:1948–55`). Delay it before proposal. The primary crashes with its newest flush lost, restarts, sees X ahead and yields. Release the request before promotion. The base is still v3, so §3.1 accepts it and chooses degraded v4. If the next probe goes unanswered, §3.1 permits service without X. That contradicts T19 and owner decision 3. There was no solo acknowledgement. This schedule is inferred.

Extend T23/T24 to **after equal to the current READY version**, with the standby retaining X but the next probe unanswered. Cover release before first read as well. Require waiting or holding when that history is possible, or establish independent evidence for any single-copy exception and put the exception to Cody. Align the RJ degraded row with that rule.

Two clarifications for the revision. P6a currently requires proof for FORCE while §4.1 waives it. Also define the nonempty unknown tail case. `last_crc=0` means unknown (`replication.h:55`), reachable on no-checkpoint replay (`engine.cpp:1328,1381–85,1431–38,1511`, `shard.cpp:2422`). A skipped comparison cannot establish equality. Test it separately from an empty shard and a known matching tail.

**BP-1 defer. BP-2 yes, leave the field out. BP-3 yes to endpoint-bound RJ with the same restart guard.** Docs and source review only.
