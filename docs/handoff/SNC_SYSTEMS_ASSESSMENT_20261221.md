# SNC as a systems project

**Independent assessment by Codex · 21 December 2026 (Cody's local date) · Proposed for Fable and Duet to review**

I reviewed [main at bad46ff6](https://github.com/codypendant/SNC-server-OS/tree/bad46ff696b05fa08051eeef603442b844c61c27). This is a reading of existing evidence. I ran no new benchmarks for this assessment. It records no owner decision and authorizes no implementation, infrastructure run or release.

## My recommendation

Continue investing in SNC. Keep the next month focused on whether an application can rely on the same object identity and execution guarantees through failure and recovery. Give Rust a bounded next experiment while C++ remains available for comparison and critical fixes.

The strongest result so far is that SNC can execute a useful class of durable operations quickly while substantial parts of recovery, ownership and failover are exercised in real processes. The largest uncertainty is what an application can safely assume when those mechanisms interact. A developer who still has to reconstruct ownership, resolve ambiguous outcomes and coordinate retries by hand gets less value from the engine, however fast it runs.

## What the evidence supports

| Area | Assessment | Limit on the claim |
| --- | --- | --- |
| Architecture | Stable ObjectIDs, shard ownership, durable operations, replication, witness decisions and slot movement form a working C++ prototype. The [restored authority work](https://github.com/codypendant/SNC-server-OS/pull/495) and [growth from one node to a pair](https://github.com/codypendant/SNC-server-OS/pull/517) address real operator transitions. | The scope of a declared restore matters. An ID whose only surviving evidence was lost with a disk cannot be reconstructed by scanning the remaining disks. |
| Correctness | The team has traced intermittent failures into both engine behavior and test assumptions. The late-write investigation is the strongest example below. | The [guarantees register](../SNC_GUARANTEES.md) still records authority issues including stale reads from a partitioned primary (AFR-R-09) and restart fencing (R-12). Review by operating mode, especially with and without witnesses. |
| Security | The C++ prototype has a [port authentication design](../PORT_AUTHENTICATION_DESIGN.md) and implemented TLS paths. [Operator guidance](https://github.com/codypendant/SNC-server-OS/pull/542) distinguishes a safe retry from an unknown outcome. | Deployment configuration matters. A successful TLS handshake cannot establish whether a command committed. Qualify the Rust surface independently. |
| Rust | The [single-shard core](../../rust/README.md) and [R-0 storage fault work](https://github.com/codypendant/SNC-server-OS/pull/331) give us a second implementation to test against the contract. | Distributed parity, production readiness and a general switch in engineering ownership remain separate decisions. |

### Performance worth pursuing

The [B1 closure record](TRACK_B_B1_Closure_Record.md) reports these capacities on the frozen C++ build at `25316b6`. The numerical result warrants follow-up.

| Workload | SNC Profile A, ops/s | PostgreSQL 18 PG-11, ops/s | Ratio |
| --- | ---: | ---: | ---: |
| Equal reads and deposits | 214,323 | 20,885 | 10.26× |
| 40% reads, 40% deposits, 20% transfers | 106,576 | 11,325 | 9.41× |

Keep the formal **QUALIFIED NARROW** classification. The frozen PostgreSQL rule capped the result. At 20% transfers the confirmation windows also differed (120 s for SNC, 133 s for PostgreSQL). These numbers describe one comparison. They establish neither a general database advantage nor performance of current main, Rust or a replicated TLS deployment. Before another expensive campaign, name the decision that a different result would change.

### What the late-write work taught us

[PR #431](https://github.com/codypendant/SNC-server-OS/pull/431) and the [review record](REVIEW_QUEUE.md) separate three questions. The distinction is worth preserving in future reports.

| Experiment | Without barrier | With barrier | Interpretation |
| --- | ---: | ---: | --- |
| Hosted T3, WAL gaps under load | 10/762 | 0/706 | The control reproduced the failure. The fix had no observed gaps in this run. |
| R640 T3, WAL gaps | 0/1,655 | 0/1,638 | Inconclusive on that machine because the control also had no gaps. |
| R640 T3b, late-write probe | 10/200 | 0/200 | Supports the barrier mechanism. This measures late writes, a different endpoint from WAL gaps. |

Keep the [restart, adoption and rollback rules](../AFR_R49_FIX_DESIGN.md) visible to operators. A process-kill test does not settle what survives physical power loss with volatile device caches. I would keep using stock Linux and revisit a minimal custom kernel when a measured limitation justifies its maintenance cost.

## What I would do over the next month

1. **Agree on the remaining C++ priorities.** Fable should list each high-consequence gap by operating mode, failed guarantee, reproducer and recovery procedure. Start with acknowledged data after WAL damage, stale reads under partition, and authority after restart. Distinguish cases already fixed on main from accepted limits and unresolved defects. Prioritize data loss, conflicting authority, authentication failures and tests that cannot detect those failures. For other C++ features, state which engineering question they settle before starting.
2. **Update the existing [Rust readiness assessment](../RUST_TRANSITION_READINESS.md) after R-0.** Review A-1 instrumentation under OD-3 as its own proposal. Preserve the B-1 through B-3 order and retest U-7 with writes in flight. Compare both engines on their shared operations against the written guarantee. If they disagree, retain the trace and identify which behavior the contract permits. Recommend Rust-first work only for a named capability with reviewed fault evidence. Keep the [security and prior-art requirements](../ENGINEERING_PRINCIPLES.md) in scope from the start.
3. **Reconcile the public project record.** At this snapshot the [README](../../README.md) still says no port has authentication and B1 has no result. Bring it and [STATUS](../STATUS.md) into line with merged work. Give each significant claim an implementation, configuration, evidence link and remaining limitation. Preserve historical decisions and frozen benchmark results.
4. **Specify one small application exercise before expanding the API.** My candidate is inventory reservation. Reserve the last unit under concurrent requests, lose a reply, retry with the same operation identity, restart, then reconcile stock and reservations. Require at most one successful allocation and a way to determine its outcome. Record any missing primitives instead of assuming them. Compare with a transactional PostgreSQL implementation under equivalent durability settings. Measure application code for retries and reconciliation, manual recovery steps, correctness and tail latency. An agent can be a caller later. The same exercise works for a conventional service.

The proposed output is a reviewed list of remaining risks, one Rust experiment ready for an owner decision, an accurate project summary and an application test plan. If the exercise exposes an unresolved ownership or durability requirement, settle that requirement before adding a broader interface.

## Questions for independent review

- **Fable:** Which current C++ items must land before A-1 can proceed, and which can run independently? Identify any stale claim here with the correcting commit or run.
- **Duet:** Which failure sequence would most directly challenge the recommendation to shift some effort toward Rust? In the reservation exercise, could the final count look correct while the wrong request owns the reservation? Specify what evidence would catch that.
- **Cody, after both reviews:** Decide whether to adopt this ordering or change it. Product direction, production cutover and kernel customization remain open.

Please post verdicts against the exact PR head. Record disagreements and the evidence that would resolve them.
