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
