# SeaweedFS and prior art for large objects in SNC

**Exploratory research · 2026-12-15 · Codex · SNC baseline [f1bc0714](https://github.com/codypendant/SNC-server-OS/tree/f1bc0714f66aa0efb9014378a568021cbb56cd8e)**

**Question.** Can SNC retain the exact evidence behind an agent decision while a separate
store handles the bytes? Start with SeaweedFS as a comparison candidate. No backend,
dependency, benchmark, new guarantee or change to Core is approved by this note.

## Start with the disputed purchase

In the [purchase example](CORE_APPLICATION_MODEL.md), an agent relied on a supplier quote.
Months later the supplier changes the PDF at the same URL. An investigator needs the exact
version the agent saw, who could read it and which decision used it. A digest can detect
substitution but cannot recover a missing PDF. A successful upload alone says nothing about
whether SNC committed the purchase.

Consider quotes, model inputs and outputs, context snapshots, receipts, recordings and
derived evidence. Keep the decision, authority, lineage and retention policy in SNC.
Compare storing small evidence with its record against keeping large immutable payloads
elsewhere. Measure where separation pays for the additional recovery and authorization work.

## Prior art and limits of the evidence

Sources below were consulted on 2026-12-15. DOCUMENTED denotes project or vendor descriptions.
PAPER denotes the published design. No upstream code was imported or audited. Pin versions,
licenses and configurations before any implementation review or experiment.

| Reference | Mechanism and evidence | Question for SNC |
| --- | --- | --- |
| [SeaweedFS](https://github.com/seaweedfs/seaweedfs) · DOCUMENTED · Apache-2.0 | The [master and volume services](https://github.com/seaweedfs/seaweedfs/wiki/Components) manage placement and pack files or chunks into volumes. Replication operates on volumes. The optional filer provides paths and an S3 gateway provides object access. | Compare direct object access with the gateway. How much metadata, repair traffic and recovery time does packing save or add at the same durability level? |
| [SeaweedFS replication](https://github.com/seaweedfs/seaweedfs/wiki/Replication) · DOCUMENTED | Replica placement, write confirmation and repair are distinct concerns. The documentation describes under-replicated volumes becoming read-only and an explicit repair operation. | What survives a power loss immediately after a successful write? Which component verifies repair before evidence becomes eligible for publication? |
| [Haystack, Beaver et al., OSDI 2010](https://www.usenix.org/legacy/event/osdi10/tech/full_papers/Beaver.pdf) · PAPER | Facebook reduced metadata I/O for photos by packing objects into large files and keeping compact lookup metadata in memory. | Measure RAM per retained version, cold index rebuild and space reclamation after deletion. Does the photo workload resemble our actual size and retention distributions? |
| [Ceph Reef architecture](https://docs.ceph.com/en/reef/architecture/) · DOCUMENTED | Clients and storage daemons use CRUSH and cluster maps to compute placement. | Can object placement change independently of SNC shard ownership while old evidence references remain valid? Measure degraded reads during rebalancing. |
| [MinIO community server](https://github.com/minio/minio) · DOCUMENTED · AGPL-3.0 | The repository was archived on 2026-04-25 and is marked unmaintained. Its S3-compatible design remains historical prior art. | Keep historical results tied to the exact release. Do not assume ongoing security maintenance or transfer those results to AIStor. |
| [MinIO AIStor](https://www.min.io/pricing) · DOCUMENTED · vendor product | MinIO points to standalone AIStor Free and distributed AIStor Enterprise. The [erasure coding documentation](https://docs.min.io/aistor/operations/core-concepts/erasure-coding/) describes distinct read and write quorums. | Evaluate the distributed edition only under suitable terms. Compare read availability, write refusal and repair cost under equivalent failures. |

AIStor is the commercial successor to consider for a distributed MinIO comparison.
Record edition, license, support, hardware and cost separately. Vendor positioning for AI,
agentic computing and analytics is a workload lead. It supplies no evidence of end-to-end
SNC performance, provenance or transactional guarantees. Likewise, a constant-time object
lookup claim does not bound network latency, namespace lookup, repair time or tail latency.

## Candidate designs and decision rule

1. **Keep evidence with SNC state where supported.** Use this as the simple control for
   small records. Measure growth in log, checkpoint and recovery work. Do not assume
   arbitrary blob sizes are supported.
2. **External immutable objects.** Evaluate SeaweedFS first if measurements justify a
   second store. This avoids building a storage cluster but introduces a second failure
   domain, another access policy and coordinated restore.
3. **Native packed storage.** Defer a custom format unless the other candidates fail a
   specified requirement. A native design would own indexing, compaction, repair, format
   compatibility and security maintenance. A comparison alone cannot justify that cost.

For ordinary file serving, prefer the simpler existing storage service. SNC must demonstrate
value in linking the exact retained bytes to a durable decision and its authority.

## Proposed invariant and failure tests

For a decision that promises retained evidence, every acknowledged reference must identify
one immutable version recoverable within the declared failure model and retention period.
Keep [SNC acknowledgement stages](../CORE_CONTRACTS.md) distinct from backend success.
[Local durability research](../AFR_001_STORAGE_COMPARISON.md) does not establish durability
across two stores. A temporary outage may prevent retrieval. Never silently return different
bytes, claim successful verification or repeat an external purchase to reconstruct evidence.

### Candidate protocol (untested)

Revised 2026-12-16 after [Duet's design review](https://github.com/codypendant/SNC-server-OS/blob/82a0591a975c3de502df2e9e585d4fa5ab771d1e/experiments/duet_review_r41_r45_fixes/REVIEW_PR339.md).
These are hypotheses to test before adoption.

1. **Capture once.** Reserve a durable operation ID scoped to a tenant and a restore epoch.
   Capture the exact bytes before the agent uses them. Bind their length and digest to the
   reservation and retain them for retries. Never fetch a changing URL again to reconstruct
   a decision. If capture is lost, record the gap and withhold the evidence guarantee.
2. **Stage privately.** Give each operation its own immutable object. Exclude cross-tenant
   deduplication and observable deduplication hits. Verify persistence before publication.
   For a power-loss claim, cut power immediately after the backend acknowledges a write in
   an isolated test and verify the exact bytes after recovery. Documentation alone cannot
   qualify a backend.
3. **Decide once in SNC.** Commit and expiry compete for the same durable reservation.
   A conditional transition from RESERVED to COMMITTED must atomically publish the decision,
   authority, policy, provenance, immutable version, digest algorithm, digest and length.
   A competing transition from RESERVED to ABORTED permanently excludes commit. A deadline
   only permits attempting that transition. On a lost reply, read the durable outcome and
   retry only with the original bytes. Acknowledge only after the required durability stage.
4. **Collect safely.** A collector may reclaim unpublished bytes only after observing the
   durable ABORTED outcome for that exact operation. Missing references or elapsed time
   alone never suffice. Keep the abort record through delayed writes and repeated cleanup.
   Reclaim committed versions only under the separate retention and deletion policy.
5. **Restore and verify.** Verify length and digest on every retrieval before releasing
   content. A backend version ID alone cannot establish identity. After a rollback, fence
   old writers and collectors, obtain a fresh epoch outside the rollback domain and reconcile
   outstanding decisions, retained snapshots and deletion records before resuming writes or
   cleanup. Quarantine unknown objects. If prior outcomes cannot be established, stop rather
   than reissue IDs or repeat an external effect.

| Injected event | Required observation |
| --- | --- |
| Pause a verified writer while expiry and collection run | If commit wins, the collector leaves the object intact. If abort wins, the resumed writer cannot publish or acknowledge. Repeat with delayed uploads and lost replies. |
| Change the quote at its URL before retry | The decision still references the captured bytes or remains incomplete. |
| Restore SNC behind the object store and create new operations | No ID reuse or adoption of old staged bytes. A stale collector cannot delete a retained version. |
| Restore the backend and reuse a version locator for different bytes | Integrity verification rejects the substitution before delivery. |
| Crash after upload, before SNC commit | No visible committed decision. Reconcile staged bytes without deleting an in-progress retry. |
| Lost upload or commit reply | Retry resolves to the same version and decision or a visible unknown outcome. No duplicate business action. |
| Failover immediately after acknowledgement, then restore stores from different points | Reconcile every live reference against retained bytes. Block a complete-recovery claim on any gap. |
| Object replaced, damaged or unavailable | Distinguish integrity failure from unavailability. Preserve the original reference and record the failed read. |
| Shard move, repair or garbage collection overlaps an active reader or retained snapshot | Retained versions survive. Reclamation requires proof that no live, staged or retained reference still needs them. |
| Cross-tenant read, revoked access or authorized erasure | Check current authority before retrieval. A digest confers no access. Enforce retention and holds across copies, backups and derived branches. Record authorized deletion separately from loss. |

## What to measure before proposing adoption

Use identical traces for many small receipts, mixed attachments and large snapshots.
Record object counts, size distribution, reuse, deletion rate, concurrency and cold versus
warm caches. Match hardware, failure domains, encryption, authentication, audit settings
and acknowledgement guarantees. Report unmatched semantics separately.

Measure decision-to-acknowledgement latency and verified retrieval at p50, p99 and p99.9,
throughput, CPU, index RAM, physical bytes per retained byte, repair traffic, restore time,
orphan counts and operating cost. Include an intentionally stale reference as a negative
control. If the checker accepts it, discard the run. Stop on missing promised evidence,
silent substitution, unauthorized disclosure or duplicate effects. Publish failure results
alongside performance. No numbers in this note are SNC benchmark results.
