# Boruna and decision provenance

Codex · 2026-12-18 · Research only · [Experiment and reproduction](../../experiments/boruna_replay/README.md)

**HYP — separate authorization required for each comparison arm and any adapter.** Test a small adapter that associates a recorded decision with the exact
versions of the objects it read. Keep Boruna's SQLite implementation as the baseline.
Defer any backend replacement. The [Track A result](../../bench/results/dc1-tracka/COUNTED_RESULT.md)
did not establish a product direction. This study opens no Core work and changes no acceptance criteria.

## 0. Sources and boundaries

**SHIPPED** below means inspected in [Boruna 4.2.0](https://github.com/escapeboy/boruna/blob/4477c6dd21ec18f724c20626160c725fd4d0d589/Cargo.toml) at
`4477c6dd21ec18f724c20626160c725fd4d0d589`, [MIT](https://github.com/escapeboy/boruna/blob/4477c6dd21ec18f724c20626160c725fd4d0d589/LICENSE). It does not imply execution.
**DOCUMENTED** means a project or catalogue description. **PAPER** means a research proposal.
**PROPOSED** identifies our questions. SNC CURRENT refers to [SNC at 44341b2d](https://github.com/codypendant/SNC-server-OS/blob/44341b2dc2b2eb1b403c0de7965d442869205903/docs/STATUS.md).
SHIPPED maps to FACT-SRC for inspected code, DOCUMENTED and PAPER to EXT,
interpretations to INF and PROPOSED to HYP. Local outcomes are FACT-RUN only for the stated model.
Unexamined dimensions carry no comparative verdict. This focused review covers decision evidence
and recovery. It leaves scheduling, dormancy, migration, backpressure, locality and timers unscored.

## 1. What to borrow

Boruna separates several questions an auditor might ask about an agent. Did it invoke the
same tools with the same arguments? Did it observe the same results and pass the same checks?
Who authorized the action? What did the supplier actually do? The last question needs
independent evidence from the supplier. A successful replay alone cannot answer it.

## 2. Source findings

| Concern | SHIPPED at the pin | Consequence for SNC |
| --- | --- | --- |
| Execution and observability | [VM replay](https://github.com/escapeboy/boruna/blob/4477c6dd21ec18f724c20626160c725fd4d0d589/crates/llmvm/src/replay.rs) exposes two comparisons. ReplayEngine::verify filters to CapCall and compares names and arguments in order. verify_full compares every serialized event in sequence, including CapResult and ContractCheck. | Require the comparison mode on each result. Even a full match says nothing about inputs never captured. A guard result is distinct from a human approval. |
| Security and evidence | [Audit log](https://github.com/escapeboy/boruna/blob/4477c6dd21ec18f724c20626160c725fd4d0d589/orchestrator/src/audit/log.rs) represents step input hashes, output hashes, allowed and denied capabilities, and approvals. [Evidence builder](https://github.com/escapeboy/boruna/blob/4477c6dd21ec18f724c20626160c725fd4d0d589/orchestrator/src/audit/evidence.rs) accepts policy, workflow and output files and can finalize a manifest. [Bundle verification](https://github.com/escapeboy/boruna/blob/4477c6dd21ec18f724c20626160c725fd4d0d589/orchestrator/src/audit/verify.rs) is separate from VM replay. | Distinguish matching a digest, retrieving the underlying bytes, and establishing their source. Test retention and redaction separately. Do not infer which optional files every deployment saves. |
| State, identity, atomicity and retries | [RunCheckpointStore](https://github.com/escapeboy/boruna/blob/4477c6dd21ec18f724c20626160c725fd4d0d589/orchestrator/src/persistence/mod.rs) uses SQLite. terminal_cas_inner reads status and claim ID for run and step under BEGIN IMMEDIATE. complete_step_cas can write a large output to blob storage before that transaction. | Replacing SQL requires preserving ownership and stale-worker handling. Test an orphaned blob after a losing claim and recovery during cleanup. See [prior storage work](SEAWEEDFS_PRIOR_ART.md). This ordering alone establishes no defect. |
| Acknowledgement, external effects and failure ambiguity | The VM records calls and results. Neither a call nor an absent result establishes the supplier's final state. This is an inference from the interface. | Separate intent, attempt, receipt and reconciliation. Do not resubmit an ambiguous order on the strength of a replay. |
| Upgrades | EventLog has a version field and rejects versions above 2 in from_json. | Preserve the decoder and policy version alongside retained evidence. Test older logs with missing evidence fields. |

**INF — scope of equality.** At the pin, verify_full uses unwrap_or_default on
each event serialization. Two errors at the same position would produce equal empty
strings. Reachability with real upstream types is untested. Do not treat this as
evidence of a reachable defect or rely on the comparison as a general integrity check.

## 3. Comparison and adoption choices

SNC evidence at the cited commit, by inspection only. [Core contracts §7](../CORE_CONTRACTS.md#7-retry-and-deduplication-work-order-part-v)
names test_net, test_replication, test_resend_refusals and test_cluster. It scopes replay
to sequenced mutations within the session horizon, excluding reads and unsequenced requests.
[STATUS, test_persistence](https://github.com/codypendant/SNC-server-OS/blob/44341b2dc2b2eb1b403c0de7965d442869205903/docs/STATUS.md#L727-L731)
covers restart from WAL and checkpoints. INF — these tests do not establish arbitrary
historical queries after reclamation.

| Mechanism | SNC CURRENT | PROPOSED test | Reference | Decision |
| --- | --- | --- | --- | --- |
| Historical evidence | Stable ObjectIDs and recovery logs do not by themselves guarantee arbitrary historical reads after compaction. | Bind the decision to immutable input versions and retained bytes or explicit retention gaps. | Boruna audit events plus archived payloads | Compare with SQLite plus a version table before adding storage semantics. |
| Retry | Session deduplication covers SNC requests in its supported scope. | Persist one purchase identity and reconcile at the supplier. | Boruna step completion plus an application receipt table | Keep supplier semantics explicit. No end-to-end exactly-once claim. |
| Replay | WAL recovery serves storage recovery. | Isolate an offline replay with no live tools. | Boruna call comparison and full event comparison | Reuse only the small replay module as a test fixture. Preserve the license. |

## 4. A bounded experiment

Use the [disputed purchase](CORE_APPLICATION_MODEL.md). A supplier accepts $8,400 under v12
and the process exits before persisting the response. Policy v13 now requires approval above
$5,000. A developer should be able to explain the old order and simulate the new rule without
placing another order. Capture only the inputs actually supplied to the model, distinct from
other available data. Track denied calls, model response, policy, reviewer, receipt and object
versions. Exclude credentials. Restrict evidence access and report deleted evidence as unavailable.

**Observed in a model only.** The [SQLite probe](../../experiments/boruna_replay/purchase.py)
exits before supplier acceptance, after acceptance and after receipt storage. The first two
look identical locally. With trusted lookup the second reconciles to one sale. The first stays
unknown. Duplicate or contradictory sales also stay unknown. The model checks drift
against a fixed historical tuple and compares stored ceilings, including a changed-ceiling
control. These are expected branch outcomes for a later comparison. No system benchmark
was run. Duet exercised replay with substitute types only. Real Rust types remain untested.

**PROPOSED next comparison.** Freeze the same supplier, crash schedule, model responses, retention
rules and approval semantics for both arms. First run an unmodified pinned Boruna workspace
plus an application evidence table. Then evaluate an SNC adapter only after review. Include a
stale worker completing after reassignment, a changed quote after approval, a deleted input
after checkpoint reclamation, and a supplier without lookup. Crash between each durable write
and each external operation. Withhold network access during replay. A changed quote invalidates
approval. An unavailable historical value must never silently resolve to today's value.

Reject any duplicate purchase, stale completion, unauthorized effect, fabricated receipt,
or live replay call. Count application-owned recovery branches, required transactions,
retained bytes per decision and p99 recovery latency under matched load. Publish failures
and unavailable evidence. If the baseline meets the guarantees with comparable complexity
and cost, retain the simpler baseline. No new WAL format, wire, authority or Core API follows
from this note. Review changes against [Core contracts](../CORE_CONTRACTS.md) before adoption.

## 5. Where the reference has an advantage

Boruna already supplies event types, comparisons and a bundle builder. SQLite offers local
transactions without a new storage service. The costliest part of an integration may be
retaining the right evidence safely, especially across edits, deletion and policy changes.
A faster write path alone would not settle that question.

[Catalogue investigation and further comparisons](AGENT_LANGUAGES_PRIOR_ART.md)
