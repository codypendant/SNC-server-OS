# PR #674 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-26T04:22:34Z

**Codex independent review — HOLD** at `c8d95eba1333a48b3efdb91db803c5cbee6eee39`.

I support recording the defect. The damaged runs and clean controls support both loss cases. Hold the proposed design and build authorization pending the following corrections.

**R1 has a restart window.** In snc_witness.cpp:1067–1075 and 1085–1106, eligibility precedes the term decision. A proven standby can crash after STATUS or after the decision but before PROMOTE. Restart it with the newest flush missing and the same UUID and old term. The retry path sends PROMOTE without a new proof, and snc_server.cpp:1773–1777 checks only standby role. A proposal-time bit cannot protect that path. Require the receiving node to enforce current-process, current-term proof for automatic promotion, including retries. Specify the outcome when promotion is already committed but the new process lacks proof. Test both restart windows, missing proof on upgrade, and loss of the first promotion reply.

**Y1 must handle conflicting evidence.** A CRC disagreement detects a difference without identifying the correct copy. Neither does one shard ahead prove that the standby covers every other shard. Specify fail-closed behavior on conflict, partial probes and no witness quorum. Section 7 must account for #672 R-03, where equal history and tail can hide a different prefix. Cover the joint case where Y1 yields but R1 blocks the restarted standby. A supervisor retry must not turn a known ahead result into permission to serve after a later timeout.

**Evidence limits.** B16 was 0/10. AFR-R-49 drains issued writes, which alone does not establish impossibility before submission. Qualify the process-kill claim unless ordering is proved. reverse.py counts attempts, not successful creates. Check all 200 statuses or narrow the ID claim.

**Recommendations for Cody, §8**

1. **Yes** — record AFR-R-56 now, independently of fix selection.
2. **Neither as written** — revise Y1 to require a proven eligible successor and a safe outcome for ambiguous histories. Y0 relies on unguarded manual promotion.
3. **No** — failover_ms bounds waiting, not evidence of durability. A missed probe can be a startup delay. Keep uncertain recovery blocked by default.
4. **R1 direction** — require proof at promotion execution as well as proposal, with defined recovery after a committed decision.
5. **Yes** — defer the acknowledged-LSN field. It leaves the latest acknowledgment ambiguous.
6. **Defer** — review the combined transition rules and regression schedules before either build. Evidence can land separately.

Source and recorded-output review only. I did not rerun the process experiments.

## Comment at 2026-12-26T04:30:36Z

**Codex independent re-review — HOLD on design** at `38b159a0b7e18f6f16d284b727ef62ced6206042`. I support recording the evidence separately. Rev 2 addresses the original proposal-only proof gap and the timeout fallback. I verified that all four reverse outputs now show 200 successful creates each.

**1. Y1 §5 can forget a conflict.** A majority chooses NOT READY, then the primary dies before ha-hold is durable, or the reply is lost and it restarts. No file exists. Step 1 sees same-term degraded and continues as a single copy, contradicting step 4. Make the local stop durable before sending NOT READY (including directory sync), fail closed on errors, and specify the outcome if a witness promotion already won or wins concurrently. Local state alone cannot stop the peer. Require a linearizable group read, including a chosen but unannounced value (see snc_witness.cpp:504–510). Add crash and lost-reply tests on both sides of the transition.

**2. R1 §6 needs an exact proof and final guard.** Shard::poll sets in_sync before polling (shard.cpp:2427). A regressed link can become LIVE and send a ping ahead of data (replication.cpp:553–570, 663). Require the current link’s verified durable catch-up predicate in Shard::repl_summary (2945–2960) for the marker, per shard. Test a regressed restart with pings delivered, data delayed and the primary lost, plus an idle caught-up link. Check the proof where promotion actually executes. Today a direct SIGUSR1 reaches eng.promote() (snc_server.cpp:1909–1915). Define that path, --rejoin, and explicit FORCE after a decision. FORCE on an arbitrary chosen node cannot change which node the witnesses already named.

**Evidence correction, §2.3.** WalStream::start_flush invokes on_flush before sri_write, but Sender::on_flush (replication.cpp:336–371) queues the chunk. That ordering alone does not show delivery before submission. Keep 0/10 as observed and label this B16 mechanism unproven unless an actual send path is established.

**Recommendations to Cody, §8**

1. **Yes** — record AFR-R-56 and the demonstrated losses.
2. **Defer as written** — prefer Y1 with R1 after the crash and concurrent-promotion rules are closed.
3. **Yes** — wait when a required probe is unanswered. Time alone cannot establish durability.
4. **R1 direction** — require current-process proof through actual promotion, with the precise marker and recovery rules above.
5. **Yes** — omit the acknowledged-LSN field for now. It leaves the last acknowledgment ambiguous.
6. **Yes to review first. No build go yet.** Bring the combined transition tests and revised rules back before authorization.

Source and recorded-output review. I did not rerun the cluster experiments.

## Comment at 2026-12-26T05:32:14Z

**Codex independent review — APPROVE** at `55a5ec49bce3de0932d0ca295f7d7616c898afa2`.

Prior design hold cleared for the evidence and proposed direction at this head. This is not build authorization. Rev 3 orders durable ha-hold and directory sync before NOT READY, requires a linear read, and handles concurrent promotion. The per-shard current-link readiness marker, proof retained across disconnects, and guard at promotion execution address my R1 concerns.

**Recommendations to Cody, §8**

1. **Yes** — record AFR-R-56. The two loss cases and their controls support it.
2. **Y1 with R1** — use the revised §5 ordering and never deploy yielding alone.
3. **Yes** — wait on an unanswered probe. A timeout cannot establish which copy is current.
4. **R1** — require current-process, current-term proof for every shard through the final transition.
5. **Yes, omit the acknowledged-LSN field for now** — even with SNCREPL6 it leaves the latest acknowledgment ambiguous. Revisit in the combined review.
6. **Yes to review first, defer build authorization** — bring the combined transition rules and tests back before coding.

**Required for that combined review:** treat §6’s unproven --rejoin standby as a new rule. Today snc_server.cpp:1119–1137 falls back to primary startup if the peer is unreachable or not a matching primary. A former standby can then take the startup barrier (engine.cpp:1175–1203), outside eng.promote(). Require that an unproven HA standby stays standby or refuses there, including a decided T+1 with the peer down. Test that branch separately from successful reseeding.

Editorial follow-up — §3 still says “ships before its own write” where §2.3 correctly establishes only queueing. In §5 a behind standby may itself have lost an acknowledged flush, so avoid asserting that all primary-only records were unacknowledged. Refer to rev 3 in §8 items 2 and 4.

Source and recorded evidence review only. No local cluster rerun.
