# How little Linux does SNC need?

**Long-term research direction · Codex · PROPOSED.** Cody wants the smallest practical Linux
foundation for SNC and is open to targeted kernel changes if measurements justify them.
This note preserves Linux as the machine substrate. It authorizes no kernel fork, deployment
change or new dependency. See the [application model](CORE_APPLICATION_MODEL.md) for the
other side of the design.

## Draw the boundary by responsibility

Linux should boot the hardware, manage memory and CPU resources, drive storage and networking,
provide isolation, and expose enough diagnostics to operate and recover a node. SNC owns
object identity, shard placement, execution, persistence semantics and recovery policy.
Determine the required kernel features from actual code paths and failure tests per target.

A small userspace, a small kernel image and low runtime interference are three different goals.
Measure each separately. A smaller image that delays a durable acknowledgment is a poor trade.

**FACT** — [SNC's durable p99 investigation](../ROUTING.md#durable-p99-the-cause) found that
busy shard threads competed with kernel I/O workers. [Prototype status](../STATUS.md) records
periodic yielding while I/O is in flight. A configuration that reserves every CPU for SNC can
starve the work needed to finish its writes. Start here before proposing scheduler changes.

## What must survive a minimal build?

| Area | Demonstrate on each supported machine profile |
| --- | --- |
| Boot and recovery | Cold boot, stable device identification, correct storage mounts, rescue access, update and rollback to a known-good image. |
| CPU and memory | Worker affinity, NUMA placement where applicable, clocks, memory pressure handling, CPU time for interrupts, housekeeping and I/O completion. |
| Storage | Required controller and filesystem drivers, io_uring, direct and synchronous writes, flush ordering, checkpoint and recovery paths, visible I/O errors. |
| Networking | NIC drivers, TCP client traffic, replication, witness communication, administrative access and failure diagnosis. |
| Operations | Security updates, necessary access controls, entropy, logs, crash capture and enough tracing to explain latency or a stuck node. |

These are candidate requirements. Build the inventory from normal execution, startup, recovery,
maintenance and injected faults. An idle boot trace will miss rarely used recovery drivers and
error paths. Keep a separate rescue image and test it against the same storage hardware.

## Experiment in increasing order of maintenance cost

1. **Baseline.** Pin the SNC commit, hardware, firmware, storage settings, kernel source and
   configuration. Record a standard supported Linux installation under an agreed workload.
2. **Minimal userspace.** Keep the same kernel. Remove one unnecessary service group at a
   time. Measure the effect of background activity separately from kernel configuration.
3. **Configured upstream kernel.** Keep userspace fixed. Version the base configuration and
   per-machine fragments. Remove unused features in reversible groups. Test CPU placement
   separately, including dedicated housekeeping capacity and interrupt placement.
4. **Targeted patch only with evidence.** Require a reproducible bottleneck, a trace identifying
   the kernel path and a comparison with available tuning and SNC-side fixes. Compare patched
   and unpatched builds at identical settings. Record an upstream path, maintenance owner,
   security update process, rollback and a condition for dropping the patch.

Record boot-to-ready time, resident memory, image size, idle CPU, throughput, refusal rate,
durable p99 and p99.9, I/O completion delay and recovery time. Repeat during checkpointing,
replication and contention. Preserve raw results and manifests. Change one factor at a time.

**Correctness gate.** Exercise crash recovery, lost replies, storage errors, fencing, failover
and rollback. Verify acknowledged writes under the same durability profile. Treat process kills
and power loss as separate evidence. Reject any candidate that weakens a guarantee, masks failures
or leaves operators unable to repair the node. Define success thresholds before testing.
If the stock kernel with minimal userspace meets them, keep that result and stop there.

**EXT** — Linux documentation on [kernel configuration](https://docs.kernel.org/kbuild/kconfig.html)
and [CPU isolation](https://docs.kernel.org/admin-guide/cpu-isolation.html) provides starting
points for experiments. Neither establishes a performance benefit for SNC.
