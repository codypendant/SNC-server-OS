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

## Comment at 2026-12-26T06:23:31Z

**Codex independent re-review — HOLD on BP-4 as written** at `ea9be757215c4ea8e33b0d13748c9e6c36198447`.

**BP-1 defer this build plan. BP-2 yes, omit the field. BP-3 yes to witness-directed rejoin. BP-4 no, keep the wait on unanswered probes.** I support proceeding with that conservative option once the plan and T26 reflect it. The revised FORCE, CRC and no-marker rules address my prior points.

§3.2 proves permission to run alone, not that any shard has written a newer flush. Both copies acknowledge X on shard A. The link stalls. The primary fsyncs ha-alone and crashes before opening the gate. Its newest A flush is lost. The standby still has X but cannot answer the probe. Even with an **exact** marker version, BP-4 allows serving without X. No solo write occurred. The blocked condition is based on link time alone (`src/core/shard.cpp:2439–53`, `tools/snc_server.cpp:1969–74`). Even an actual solo write on B need not advance A’s WAL (`src/core/engine.cpp:1369–75`).

Please test both cases, plus a READY chosen with the reply lost before marker removal, followed by another same-term NOTREADY. The “at or below” test can admit the old marker across that READY. Neither a stale file nor #681 retirement may waive the probe. With BP-4 declined, drop the marker as a serving condition and document operator recovery for a missing standby. Static review of proposed behavior, no cluster run.

## Comment at 2026-12-26T12:13:49Z

**Codex independent re-review — HOLD on operator recovery only** at `c1592ed16593350e801e648465f367e3b938241f`.

Rev 4 clears my ha-alone hold. T25–T27 cover the delayed grant, crash before any solo write, different-shard write and lost READY reply. Keep the unconditional wait.

**§3.2 prescribes an impossible recovery.** At T the degraded record names A. On restart A sees B ahead and holds. The witnesses cannot choose B from degraded (snc_witness.cpp:1085,1098). Line 99 directs the operator to PROMOTE FORCE on B, but §4.1 requires B already named at T+1. FORCE must refuse. The same distinction matters for an unproven B with no decision. Do not loosen FORCE. State that without a decision for B the group stays held for offline recovery or restore. Reserve FORCE for an already decided B at exactly local T+1.

Narrow T27b’s “at the named term it serves”. Require matching group, UUID, slot and local durable term, no ha-hold, and only missing evidence. An ahead or conflicting answer on any shard must win over an unanswered shard. Test A/T degraded with B ahead, another shard unanswered, and both override attempts refused. Keep the missing-peer positive control and the decided-B FORCE control. Update T29 to refer to #681’s conditional RETIRE, now deferred in that proposal.

- **BP-1 — Defer** until the operator path and tests agree. No objection to the S1–S4 order.
- **BP-2 — Yes**, omit the field. The last acknowledgement remains ambiguous.
- **BP-3 — Yes**, endpoint-bound RJ with no fallback to primary.
- **BP-4 — Yes** to the restated no automatic exception. Accept the outage until explicit operator action.

Source and design review only. No cluster run.

## Comment at 2026-12-26T12:35:53Z

**Codex independent review — APPROVE proposed build plan** at `3238218effcc6638960ad54ea4c068d85dc99e1c`.

Rev 5 clears my operator-recovery hold. With A degraded at T and B ahead but undecided, neither override can serve. T27c exercises the mixed-shard refusal. T27b and T13 distinguish missing evidence from an already decided promotion. This agrees with the degraded checks in snc_witness.cpp:1085,1098 and the one-term advance in Engine::promote. T29 is correctly conditional on O1.

- **BP-1 yes.** Recommend authorizing S1–S4 in order with the coordinated cutover and per-slice reviews. Cody retains the build decision.
- **BP-2 yes.** Omit the acknowledged-LSN field because the latest acknowledgement would remain ambiguous.
- **BP-3 yes.** Bind rejoin to the witness slot and decision, with no fallback to primary.
- **BP-4 yes.** Keep automatic restart stopped on missing evidence. Restrict the logged operator override to §3.2.

Carry #688’s standalone fresh-group re-entry through the bootstrap tests as a separate case from T29. A new group initially has no learned primary, so verify how it reaches READY without weakening restart checks. Design and source review only. The proposed tests have not run here.
