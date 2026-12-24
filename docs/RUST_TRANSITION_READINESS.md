# Rust transition readiness assessment

**Codex independent assessment · 2026-12-15 · PROPOSED for review**

Assessed [main at 136eb2f5](https://github.com/codypendant/SNC-server-OS/tree/136eb2f597e376ba60f123d35d62ff5b6b05d8d7).
Cody requested a formal assessment. This record recommends a next step. It grants no implementation,
dependency, benchmark, contract or deployment approval.

## Decision requested

**Proceed to review of a bounded Rust test increment (R-0). Defer a general transfer of engineering
work to Rust.** The Rust shard can already answer a useful question independently. When storage fails,
does a successful durable reply still predict what survives recovery? The team can test this before
building replication, changing the commit pipeline or adding a TLS dependency.

| Decision | Assessment | Evidence that would change the assessment |
| --- | --- | --- |
| Keep Rust as the production target | KEEP, already decided in [SNC-ADR-RUST-001](adr/SNC-ADR-RUST-001.md) | Reopen only by a separate architecture decision. |
| Resume bounded Rust validation | READY for an owner decision on R-0 | Approve the comparison direction if still outstanding, then authorize the named test scope separately. |
| Make Rust the default for new single-shard engine work | CONDITIONAL | Demonstrate the storage and shared-behavior gates below. Review each proposed increment against its affected guarantees. |
| Replace the distributed C++ reference or deploy Rust | HOLD | Requires independent evidence for recovery, ownership, replication, fencing, resource bounds and authenticated operation in the intended deployment. |

The [owner's research directive](handoff/SNC_Rust_CXX_Research_Direction_20261210.txt) and
[comparison plan, revision 4](RUST_CXX_COMPARISON_PLAN.md) govern the experiment.
[PR #256's review](handoff/PR256_Codex_Review_20261212_Rereview.md) approved documentation.
This assessment updates the evidence behind that plan without changing its decision IDs or thresholds.
The Rust timing exceptions for slices 1 and 2 are recorded in [STATUS](STATUS.md).

## Evidence at the assessed commit

This is a source and evidence review. Codex did not rerun the suites for this assessment.
“Recorded” below means a result reported by the project. A test definition establishes coverage intent.

| Area | Evidence | Consequence |
| --- | --- | --- |
| State and identity | [Rust core](../rust/README.md) implements a single owner, ObjectIDs, create, execute, delete, WAL and recovery. [The crate](../rust/src/lib.rs) denies unsafe code outside one module of Linux calls (`rust/src/sys.rs`). | Enough common operation semantics for an independent comparison. No evidence here for concurrent ownership transfer. |
| Differential coverage | [The test](../rust/tests/differential.rs) drives a C++ server and an in-process Rust shard, normalizes replies and checks restart state. [Rust CI](../.github/workflows/rust.yml) invokes it explicitly. | Preserve the seeds and normalization rules. This does not compare two network servers. |
| Durability | [Recorded results](../rust/README.md) include 20/20 replay marks and a negative control on a VM loop device. [C7](../rust/durability/c7.py) covers write failures and rollover. | Unverified sync and recovery paths remain. VM replay cannot establish physical power-loss protection. |
| Corruption | [Recovery tests](../rust/tests/recovery.rs) distinguish older corruption from damage inside the final flush window. U-1 records possible loss of acknowledged records there. | Keep AFR-D-02 separately open. Passing C7 cannot establish arbitrary corruption safety. |
| TCP | [Rust server](../rust/src/bin/snc_rs_server.rs#L79-L149) retries accept errors immediately and writes replies synchronously from the shard loop. D-8 and U-9 remain open. | A slow reader can stall unrelated work. Require bounded replies, progress for healthy clients and bounded accept retries before network comparison. |
| Distributed behavior | Rust lacks multiple shards, checkpoints, sessions, index, transfers and replication. [C++ status](STATUS.md) records a broader implementation. | Count missing capabilities as unsupported. Do not award parity or charge a missing feature as a speed advantage. |

### Changes since the comparison plan

- [B1 closed](handoff/TRACK_B_B1_Closure_Record.md) as **QUALIFIED NARROW**. Its fixed baseline and
  results belong to the C++/PostgreSQL experiment. They provide no Rust performance verdict.
- Rust M1 [#265](https://github.com/codypendant/SNC-server-OS/pull/265) and C++ fixes
  [#266](https://github.com/codypendant/SNC-server-OS/pull/266),
  [#267](https://github.com/codypendant/SNC-server-OS/pull/267),
  [#268](https://github.com/codypendant/SNC-server-OS/pull/268) and
  [#269](https://github.com/codypendant/SNC-server-OS/pull/269) merged. Refresh the discrepancy
  register for group recovery, refused-create IDs, U-7 replies and lease authority. Recheck residuals
  individually. A merge alone does not prove a guarantee. Pin the actual integrated comparison commit
  and its CI evidence under OD-7 before counting results.
- The [index contract](CORE_CONTRACTS.md) now includes R-5 durability waits. Carry the rule into a
  future Rust index review, including absence and non-OK responses. Exclude INDEX from shared cells today.

## First increment and stop rules

**R-0 (proposed, test only).** Extend the existing C7 harness on isolated disposable storage. Retain
the current cases and use the same acknowledgement boundary. For each new case record the target
operation, observed fault, exit status, last acknowledged and last issued operation, recovered state,
and a no-fault control. Preserve the disk image and logs on disagreement.

| Fault point | Required observation |
| --- | --- |
| Sync after a successful WAL write | Prove the full write succeeded and the subsequent sync failed on that segment. No durable success for that flush. Previously acknowledged operations survive reopening on healthy storage. |
| First segment creation at open | Inject header write, file sync and directory sync failures separately. Expect an open error and server exit 1 before serving. |
| Segment creation at rollover | Repeat each creation fault during rollover. Expect a fatal abort. Verify the acknowledged prefix and report any manual recovery needed. |
| Sync of recovered segments at open | Refuse to serve on the failed open. Verify the acknowledged prefix after a clean retry. |
| Recovery read error | Fail closed. Preserve evidence that an I/O error was not accepted as end of log or used to discard acknowledged history. |

Require a trace or operation-specific diagnostic with the actual OS error for each fault.
The shared "WAL write" message covers both write and sync. Use a fault that permits the write
and fails the flush. A blanket device failure can stop direct I/O before sync. Record direct
or buffered mode and distinguish the individual creation steps even when rollover aborts.

For each recovery case, remount or evict cached pages in the disposable VM after arming the fault
and before reopening. Prove the intended read or recovered-segment sync returned an error to
the process. Clean pages may need no writeback. Capture the exact diagnostic and classify read
EIO as an I/O failure even if the current server reports corruption. Never infer media corruption
or authorize repair from that label.

An unreached or unproven fault is **UNTESTED**. A missing acknowledged operation, successful service after a fatal
open error, duplicate application or unexplained result **stops advancement**. An issued operation
with a lost reply may survive. Judge its outcome under the applicable contract. Classify every
discrepancy using [the comparison register](RUST_CXX_COMPARISON_PLAN.md) and the
[guarantee classes](SNC_GUARANTEES.md). A known C++ defect cannot define correct Rust behavior.
If R-0 reveals a defect, report the reproducer and review the fix under the authorized scope.

**Exit evidence.** Fable records exact SHAs, toolchain, device and mount settings, test selections,
seeds, logs, negative controls and unresolved cases. Codex checks the oracle against the applicable
contract. Duet challenges fault reachability and false passes. Present the resulting coverage table
to Cody before the next increment. Keep unknowns visible even when both engines agree.

## When to shift new work

1. **After R-0**, propose A-1 instrumentation under OD-3 separately. Keep Stage A in-process results
   exploratory until the plan's criteria and counted run are approved. Preserve both drivers' differences.
2. **Stage B**, one decision at a time. Review the pinned loop, pipelined commit and nonblocking replies
   in the existing B-1, B-2, B-3 order. Recheck U-7 with writes in flight. Run the same client against
   both TCP servers on the shared subset and test slow readers and persistent accept errors. Reject
   comparisons that silently change durability, admission, workload or storage settings.
3. **At the next readiness review**, recommend Rust-first ownership only for a named capability with
   passing fault evidence, contract coverage and independent review. Preserve C++ as a comparison target.
   Any further C++ feature should identify the architecture question, defect or reference maintenance
   it serves. Avoid duplicating a feature solely to keep the languages symmetrical.
4. **Before distributed expansion**, require a separate design and failure matrix for checkpoint replay
   including deleted versions, shard ownership, retry identity, replication, promotion and fencing.
   Keep production readiness and any R640 campaign separate decisions.

### Authentication boundary

[PR #322's proposal](PORT_AUTHENTICATION_DESIGN.md) concerns a distributed reference that already
has replication and witness channels. Rust already serves TCP v0. It lacks authenticated transport.
[Fable recorded Cody's approval](https://github.com/codypendant/SNC-server-OS/pull/329#issuecomment-7752031331)
of PA-1 through PA-6 with one-year certificates. Each implementation slice remains separate.
Keep the Rust server outside secure deployments and verify the proposed loopback restriction
before relying on it. The C++ OpenSSL 3.5 LTS selection leaves the Rust provider open.

Share protocol fixtures and expected outcomes across implementations. Before a Rust transport is
eligible, test compatible clients and servers in both directions, identity and role refusal, missing
protocol negotiation, certificate rotation and fail-closed startup. Record supported versions,
security patch provenance and actual cryptographic providers for each build. Measure each engine
with equivalent security settings. No TLS work is required to run local R-0.

### Proposed security evidence by stage

Apply Cody's [security principle](ENGINEERING_PRINCIPLES.md) at each decision. The
[discussion record](handoff/SECURITY_FOUNDATION_20261215.md) explains the proposed release checks.
Record the commit, configuration, test, observed result and remaining gaps for each applicable claim.

| Decision | Evidence to request |
| --- | --- |
| Local R-0 fault tests | Use disposable storage and synthetic inputs without live credentials or external listeners. Use a disposable runner VM. Verify the dedicated loop device, device-mapper target and mount before injecting faults. Restrict device changes to that stack. This exercises durability only. |
| Rust ownership of a capability | Identify who controls inputs and bound resource use. Document invariants at each unsafe or foreign call and test the relevant error paths. Explain any new dependency and its patch source. |
| Network exposure | In addition to transport tests above, demonstrate that authenticated callers with insufficient permissions cannot read or mutate protected objects. Verify denials leave no sensitive data in logs. Test resource bounds and continued progress under slow peers. |
| Deployment | Attach the SBOM, advisory dispositions, running library versions, update and rollback results, and evidence of audit integrity across recovery. Report performance with all required protections enabled. |

Flag missing evidence explicitly. A local pass cannot establish network or deployment readiness.
A performance gain cannot compensate for a failed security requirement.

## Review record

| Item | State |
| --- | --- |
| Independent assessment | Codex recommendation at the baseline above |
| Integration and adversarial review | [Fable](https://github.com/codypendant/SNC-server-OS/pull/329#issuecomment-7752031331) and [Duet](https://github.com/codypendant/SNC-server-OS/blob/c90c43c2a9164d0a0d04535be9c34fdd5a7f28df/experiments/duet_review_r41_r45_fixes/REVIEW_RUST_R0.md) reviewed 7068d5f; both approved the revision at b940dad, merged as ded04ab. R-0 then merged as [PR 331](https://github.com/codypendant/SNC-server-OS/pull/331) (`6220474`, 2026-12-16) after Codex and Duet approved its head. |
| Owner disposition | R-0 scope is separate from the authentication decisions. Record the exact scope and commit separately for any authorized work. |
