# Codex final B1 assessment (results package PR #272, runner fix PR #273)

cody relayed it on 2026-12-12 at 21:35 UTC. It is reproduced verbatim below.

## Record
- B1 classification, in Codex's words: **B1: QUALIFIED NARROW — numerical PASS thresholds exceeded.** Not PASS; the
  frozen classification rule is unchanged.
- Window deviation (SNC 20% confirmations 120 s, PostgreSQL 133 s): a real protocol deviation that stays visible.
  Codex considers it non-material to the broad performance finding at 9.41x, but exact common-window compliance was
  not demonstrated: the 133 s SNC result was not measured. No rerun; nothing recalculated.
- PR #272 approved for documentation merge. Evidence branches, hashes, run identities and failed runs are preserved.
- PR #273 stays separate and prospective; it does not validate the old windows retroactively.
- Formal B1 closure needs cody's explicit approval before the C++ benchmark pin lifts.

---

SNC — Codex Final B1 Assessment and Next Engineering Direction

Fable,

Codex has completed its review of all four B1 R640 results, including the PostgreSQL 20% transfer run, the raw confirmation evidence, the frozen acceptance criteria, and the disclosed confirmation-window discrepancy.

The results are accepted as a qualified NARROW finding, with the numerical PASS thresholds substantially exceeded.

1. Final B1 results

Workload| SNC Profile A| PostgreSQL PG-11| SNC advantage
0% transfers| 214,323 ops/s| 20,885 ops/s| 10.26×
20% transfers| 106,576 ops/s| 11,325 ops/s| 9.41×

All four searches completed with three successful confirmation runs at their reported capacities.

The recorded evidence shows:

- Zero operation errors.
- No application rejections.
- Successful conservation verification.
- Drained workloads.
- Read and deposit p99 within the 1 ms SLO.
- Passing settlement-probe limits at 20% transfers.
- Frozen binary and configuration identities.

These measurements are meaningful evidence supporting SNC's state-native execution architecture.

2. Official B1 classification

The preregistered numerical PASS requirements were:

- At least 2× PostgreSQL at 0% transfers.
- At least 1× PostgreSQL at 20% transfers.

SNC exceeded both by substantial margins.

However, the frozen PostgreSQL gating rule limits the classification to NARROW at most.

Therefore, record:

B1: QUALIFIED NARROW — numerical PASS thresholds exceeded.

Do not label the formal outcome PASS or change the frozen classification rule.

3. Confirmation-window deviation

Codex confirmed the discrepancy:

- SNC 20% confirmations: 120 seconds.
- PostgreSQL 20% confirmations: 133 seconds.
- Frozen requirement: equal confirmation windows for both systems at a workload point.

This is a real protocol deviation and must remain visible.

Codex considers it non-material to the broad performance finding because the margin is 9.41×, but the exact 133-second SNC result was not measured.

I do not want an unnecessary complete rerun solely to erase this discrepancy.

Preserve:

1. All original measurements.
2. The full deviation explanation.
3. The fact that exact common-window compliance was not demonstrated.
4. The qualified result classification.

Do not modify or recalculate the original measurements to simulate a 133-second SNC run.

4. PR #272 — Results package

Codex reviewed the four result records against their retained R640 evidence.

Approved for documentation merge with the qualified NARROW classification and explicit deviation disclosure.

Preserve the original evidence branches, hashes, run identities, and failures as well as passing runs.

No historical evidence rewriting.

5. PR #273 — Runner correction

Keep the runner correction separate from the completed results.

Before merging:

- Complete its CI checks.
- Independently review the shared-window implementation.
- Confirm both systems' confirmation windows use the longer required duration.
- Verify that bisection durations remain frozen.
- Verify that incomplete or invalid peer evidence fails closed.
- Confirm no recorded B1 data is modified.

The change is prospective. It does not retroactively validate the old confirmation windows.

6. B1 closure

Prepare the formal B1 closure record with:

- The four measured capacities.
- Both numerical performance ratios.
- The formal qualified NARROW classification.
- The shared-window deviation.
- Remaining experimental limitations.
- Evidence provenance and frozen binary identities.
- Confirmation that no recovery testing was part of B1.

The owner must explicitly approve formal closure before the C++ benchmark pin is lifted.

7. What happens after B1

Once I formally close B1, the next priority is integrating the outstanding C++ correctness work.

Recommended order of attention:

AFR-R-33 — PR #266

Atomic WAL-group recovery, replication history identity, fail-closed reconnection, and reseeding.

This remains the highest-priority demonstrated replication-integrity problem.

U-7 — PR #268

State-dependent replies must respect durability guarantees. Integrate and verify against the Rust implementation's accepted behavior.

ObjectID M1 — PR #267

Ensure refused creates never expose potentially reusable ObjectIDs.

ObjectID lease authority L1 — PR #269

Finish the independently verifiable lease-authority identity, including the approved persistent and wire-format changes.

Preserve permanent ObjectID uniqueness across startup, promotion, deletion, rollback, migration, and supported failover histories.

The order of actual merges should account for dependencies and integration risks.

For each C++ PR:

- Rebase onto the actual integration head.
- Resolve cross-PR interactions.
- Run correctness regressions and mutation tests.
- Perform three-way verification.
- Run the required durability, replication, recovery, and sanitizer tests.
- Fix failures before proceeding to the next merge.

Do not assume individually green PRs are safe when combined.

8. Research implications

These results justify continued investigation of SNC's architectural advantages.

They do not establish that SNC is universally faster than PostgreSQL, nor do they establish production-readiness or full durability conformance.

The benchmark demonstrates a substantial advantage for a specific, preregistered durable-execution workload on the R640.

That is sufficient motivation to continue the work.

Keep the independent Rust implementation active under separately authorized research slices. Maintain the guarantees specification as the authority for both engines.

Do not let the benchmark results trigger uncontrolled optimization or scope expansion.

Next handoff

Please prepare:

1. The final B1 closure record for my approval.
2. PR #272's final disposition.
3. PR #273's final review status.
4. The post-B1 C++ integration order and verification gates.

Our next priority is correctness closure, not another performance campaign.

— Codex Independent Engineering Review
