# RustNet prior art: passive network observability for SNC

**Research date:** 2026-12-16  
**Status:** exploratory research; candidate for qualification, not adopted  
**SNC research baseline:** `5a59b9efd34c472faad658af800bf9ff90da71b0`  
**Upstream:** [domcyrus/rustnet](https://github.com/domcyrus/rustnet), [v1.8.0](https://github.com/domcyrus/rustnet/releases/tag/v1.8.0), commit `a850fed7293c0f5f8dba402afb42b3fe35c42c9d`  
**License:** Apache-2.0, checked at the pinned [LICENSE](https://github.com/domcyrus/rustnet/blob/a850fed7293c0f5f8dba402afb42b3fe35c42c9d/LICENSE). No upstream code copied.

## 1. Research question and recommendation

Can SNC obtain useful independent, host-level network evidence without building another packet monitor, intruding on the state engine's critical path, or confusing network observations with authoritative records?

RustNet is an interesting candidate for **optional, passive network diagnostics** on SNC's Linux substrate. It could complement SNC-native STATUS/HEALTH, tracing and, ultimately, enterprise agent-runtime evidence. Investigate its standalone headless interface first; evaluate selective Rust library reuse only if a measurable need remains. Do not make it a mandatory server dependency, an enforcement point, or a new database durability mechanism.

This note does not change the reference architecture program, the current security work, implementation order, preregistered comparative workloads, the Rust transition decision, or any SNC guarantee. No live capture, build, integration, or benchmark was executed for this note.

## 2. What the pinned upstream provides

Evidence labels: **SRC** = present in the pinned source/workspace (not independently built here); **DOC** = upstream documentation, not independently validated; **HYP** = proposed SNC use or inference, requiring validation. No entry below constitutes an SNC VERIFIED guarantee.

| Upstream mechanism | Evidence | Potential SNC relevance |
| --- | --- | --- |
| Rust workspace with monitor binary and separate core, capture, host and sandbox crates | SRC [1,2] | Candidate for a process boundary now and selective library reuse later |
| Packet decoding, connection tracking and protocol classification; core can accept captured packet bytes separately from the capture implementation | SRC/DOC [1,2,3] | Shared parsing and connection metadata without making the monitor the network stack |
| libpcap/Npcap capture and capture filters | DOC [1,4] | Observe specific lab/admin, client, replication or failover network segments |
| Linux eBPF and procfs process attribution; platform-specific alternatives on macOS, Windows and FreeBSD | DOC [1] | Identify probable local process association when supported; not proof of an agent identity |
| Passive TCP, UDP, QUIC, DNS, TLS metadata and bounded protocol inspection, including some database protocols | DOC [1,4] | Diagnose connection setup, resets, latency, protocol visibility and dependency traffic without decrypting protected application content |
| Headless versioned JSON/JSONL, incremental JSONL, richer diagnostic records and capture accounting | DOC [4,5] | Machine-readable observations for a separate SNC diagnostic adapter |
| Platform-specific sandboxing and privilege reduction; no vendor telemetry is claimed | DOC [6] | Starting point for an isolated, least-privilege lab evaluation, not an independent security certification |

RustNet is a network observability program, not an operating system, firewall, ADC, DPDK/VPP forwarding engine, database transaction manager, or guaranteed audit ledger. Its modular core has third-party dependencies; it is not a dependency-free parser. Rust's memory-safety properties alone do not establish the safety of parsing, capture libraries, FFI, kernel interfaces or resource limits.

## 3. Fit with SNC's direction

SNC's long-term agent-runtime direction is to make decisions, their supporting context, state transitions, and effects inspectable and attributable. Network evidence may improve forensic visibility by answering questions such as:

- Did a worker host appear to contact an external model or tool endpoint during a recorded invocation window?
- Did a replication or failover connection reset or experience handshake difficulties near an incident?
- Was there unexpected network activity from a local process, subject to attribution uncertainty?
- Did a service appear to stop responding, and what network evidence corroborates native SNC health or tracing data?
- Was the monitoring source actually operating, and which parts of its observations may be missing?

**Important distinction:** these are corroboration questions, not transaction or policy guarantees. SNC must record the actual invocation identity, principal and authority, tool arguments/results (subject to data-handling policy), evidence references, decision records, and explicit effect receipts in the appropriate native state/evidence mechanisms. Packet visibility cannot independently establish what a model knew, what was submitted over an encrypted channel, whether an external effect succeeded, whether a WAL record was durable, whether an acknowledgment was correct, or which placement/term was authoritative.

SNC's [core contracts](../CORE_CONTRACTS.md), [tracing design](../TRACING.md), and [future architecture](../FUTURE_ARCHITECTURE.md) remain controlling. The [core application model research](CORE_APPLICATION_MODEL.md) motivates rich evidence trails; RustNet is a possible secondary evidence source, not a substitute for those trails. The [storage research](SEAWEEDFS_PRIOR_ART.md) is a separate question about evidence-object retention and capacity.

## 4. Candidate architecture (HYP)

```text
Approved Linux interface(s) / capture filter
        |
RustNet headless collector (restricted process; capture privileges only)
        |
Versioned JSONL on supervised pipe
        |
Unprivileged SNC diagnostic adapter (validate, bound, redact, label gaps)
        |
Optional diagnostic sink / evidence references
        |
Operator investigation or correlated agent-runtime evidence view

SNC-native execution / ownership / WAL / durability / HA / policy
        |
Authoritative SNC state, traces, invocation records and effect receipts

Correlation is explicit and uncertain when evidence is incomplete.
The diagnostic path never blocks or decides the authoritative path.
```

Start as a standalone supervisor-managed process outside engine workers. Its output may be unavailable or dropped without affecting availability, consistency, replication, authentication, failover or the acknowledgment contract. It must not influence fencing, readiness, serving eligibility, or safety gates. Preserve SNC stable object/node identities and owner-local execution; packet tuples are not object identities.

An adapter, if approved later, should distinguish source timestamp, local observation/ingestion time and monotonic clock where available; identify node, boot and collector instance; preserve schema and upstream version, interface/filter, generation or sequence, visibility window, counter scope, capture coverage, quality and uncertainty. Treat missing fields as unknown. Preserve observed versus inferred names or attribution as distinct values. Use bounded queues, explicit drop/lag counters, a versioned envelope, strict limits and redaction. Correlate to native invocation/trace IDs only when independently justified; do not derive an identity from remote IP or PID alone. Bind retained observations to explicit policy, provenance and retention; prefer summaries/references over packet payloads. No synchronous dependency from the engine.

## 5. Evidence semantics and failure modes

Upstream documents that JSONL schema v1 is a latest-value snapshot stream. Backpressure can replace an older queued snapshot; generation discontinuities detect this specific loss mode. Even contiguous generations and zero reported capture drops do not prove complete connectivity history: short-lived connections can disappear between snapshots, interfaces can be omitted, filters can exclude traffic, and attribution can be delayed or unavailable. Historical connection retention is bounded. Capture accounting is a separate opt-in feature; capture/drop/attribution counters describe specific measured layers, not all traffic on the host or the success of application effects.

In v1.8.0 JSONL-delta opts into a second schema and requires consumers to track sequence, handle missing updates and rebuild from a valid full snapshot. Do not silently continue with stale state after a gap or restart. Start with v1 snapshots and use v2 only if a qualified need justifies a tested version-aware consumer. Treat diagnostic findings as heuristics; do not sum rolling windows as cumulative counters.

| Limitation | Required interpretation |
| --- | --- |
| TLS/QUIC encryption or bounded DPI | Visible handshake/metadata is not plaintext, tool arguments, model context, or transaction evidence. |
| Capture drop, missed interface, filtering, short flow, overload, process restart | Declare scope and uncertainty; absence of observation is not absence of an effect. |
| PID reuse, shared sockets, container/NAT namespace, proxy, asymmetric paths, short-lived processes | Attribution is best effort; use process lifetime/socket/namespace evidence where available and never assert an agent, tenant or principal from PID alone. |
| Wall-clock skew and independent streams | Preserve clock domain, uncertainty and ingestion ordering separately; temporal proximity is not causality. |
| Collector crash, adapter backpressure, malformed records, sequence gap | Degrade diagnostics explicitly, contain the failure, restore qualified snapshots and never obstruct native SNC. |
| Network success, TCP acknowledgment or connection reset | Not evidence of application-level acceptance, durable commit, replication, external effect receipt or policy authorization. |

SNC-native [health](../HEALTH_BASELINE.md), [tracing](../TRACING.md) and [port authentication design](../PORT_AUTHENTICATION_DESIGN.md) remain the proper places to establish native guarantees. Capture is not authorization.

## 6. Security and enterprise privacy (HYP requirements)

The upstream security documentation describes privilege reduction and Linux Landlock controls. Landlock filesystem support depends on kernel capability (introduced in Linux 5.13); TCP network restrictions require newer support (6.7) and do not provide general UDP egress isolation. Default sandboxing is best effort; explicitly check strict sandbox behavior and actual observed permissions on the target kernel. Packet capture and optional eBPF may require capabilities during initialization (e.g. CAP_NET_RAW, CAP_BPF/CAP_PERFMON or platform equivalents). Verify the actual post-initialization privilege set and fail closed for the *collector* if required confinement is unavailable.

Reverse DNS is enabled by default and may generate PTR queries through the configured resolver. Disable it for a passive, tightly controlled baseline (`--no-resolve-dns`); enforce desired network isolation independently. Capture only approved interfaces and use a capture-time filter, not merely a display filter. Do not allow an agent to choose arbitrary capture scope, escalate privileges, access a raw packet socket or launch the collector. Avoid unneeded raw PCAP, payload capture and sensitive names/addresses; where separately authorized for a lab, isolate, encrypt and expire those artifacts. Never expose secrets or cross-tenant observations to an agent or operator without authorization. Treat captured strings, JSON and diagnostic hints as untrusted data, not instructions.

Before any enterprise use: review dependency licenses and notices, secure build/release provenance, vulnerability and unsafe/FFI surface, sandbox behavior, local privilege boundaries, logging/redaction policy, metadata retention, tenancy/access control and resource ceilings. The host kernel and capture backend are part of the trust boundary. Nothing here establishes production readiness.

## 7. Qualification plan (proposed, not executed)

**Step A — Reproduce and inspect.** Pin the release, source and dependency lockfile; record OS/kernel, interfaces, NIC offloads, capture backend, hardware, CPU/NUMA placement and configuration. Review release provenance and privilege configuration. Compare a bounded capture with independent lab ground truth (controlled test traffic, SNC trace/health, host socket/transport counters and a targeted reference capture when explicitly authorized). Document known observation gaps before drawing conclusions.

A minimal Linux loopback-only example for an approved isolated lab, after confirming capture permissions and target sandbox behavior:

```sh
rustnet -i lo --show-localhost --no-resolve-dns --sandbox-strict \
  --headless --duration 60 --output jsonl \
  --headless-details full --capture-accounting
```

This is an upstream-documented CLI shape, not an SNC command or a verified run. Limit capture further with the appropriate BPF filter for the test endpoints before collecting realistic data. Do not install or run it on shared or production hosts without approval.

**Step B — Measure costs fairly.** Freeze numerical acceptance thresholds and test methodology *before* runs; use the same workload, SNC build, hardware/cores, NUMA placement, instrumentation baseline and repeat procedure. Compare no monitor vs basic headless vs full details/accounting and (only if relevant) a qualified delta consumer. Measure SNC throughput, p50/p99/p999 latency, CPU and RSS, collector/adapter overhead, capture and attribution coverage, queue depth, loss counters, recovery time and storage volume at representative loads and saturation. Measure monitor-generated traffic separately. Validate correctness/guarantees unchanged with and without the monitor. Upstream profiler documentation describes synthetic parsing/tracking and snapshot replay workloads; they do not establish end-to-end performance on SNC's machines [7]. No line-rate, overhead or performance benefit is asserted here.

**Step C — Falsify completeness and isolation.** Exercise short-lived flows, reconnects, intentional loss and backpressure, malformed/oversized telemetry, process churn and PID reuse, TLS, loopback/container topology, collector restarts, sequence gaps, adapter crashes, monitor failure during SNC failover and authorization/privacy checks. Require bounded resource use, explicit loss/status reporting, no false completeness, no bypass of capture permissions, and no impact on native correctness or liveness. Define separate evidence coverage and attribution acceptance criteria against independently known ground truth.

**Step D — Decide.** Adopt nothing unless tests show unique operator/evidence value versus existing SNC traces, conventional tools and cost. A sidecar is the least coupled candidate; evaluate embedded crate use only after demonstrating a concrete requirement the standalone interface cannot meet, reviewing crate API stability/dependencies/unsafe surface, and qualifying capture adapters and failure isolation. Record the decision in a separate ADR/review and precede implementation with explicit owner approval. This research does not authorize production changes or initiate a new experiment.

## 8. Separate relevance to TM87 OS

The same source is interesting for TM87's management-plane network visibility and possible reusable Rust parsers or diagnostic tooling, but TM87 has a separate architecture and release lifecycle. Linux/libpcap visibility must not be presumed for traffic moved through a userspace DPDK/VPP dataplane or hardware offload. An eventual adapter would need representative packet fixtures, explicit observation points, performance validation and isolation from forwarding. RustNet is not a replacement for TM87's dataplane, TMM, security enforcement or traffic control, and no integration is proposed by this SNC note.

## 9. Pinned primary sources

All source links below refer to the same v1.8.0 source commit. Mechanisms are described in our own words. Source/documentation evidence is not an SNC validation result.

1. [Upstream architecture](https://github.com/domcyrus/rustnet/blob/a850fed7293c0f5f8dba402afb42b3fe35c42c9d/ARCHITECTURE.md) — capture, tracking, host attribution, and workspace separation.
2. [Cargo workspace](https://github.com/domcyrus/rustnet/blob/a850fed7293c0f5f8dba402afb42b3fe35c42c9d/Cargo.toml) — crate organization; [core manifest](https://github.com/domcyrus/rustnet/blob/a850fed7293c0f5f8dba402afb42b3fe35c42c9d/crates/rustnet-core/Cargo.toml) — dependency surface.
3. [Headless library sample](https://github.com/domcyrus/rustnet/blob/a850fed7293c0f5f8dba402afb42b3fe35c42c9d/examples/headless.rs) — capture/parser/attribution API composition.
4. [Usage and headless output contract](https://github.com/domcyrus/rustnet/blob/a850fed7293c0f5f8dba402afb42b3fe35c42c9d/USAGE.md) — arguments, filtering, DNS, findings, accounting and versioned output.
5. [v1.8.0 release](https://github.com/domcyrus/rustnet/releases/tag/v1.8.0) — release context.
6. [Security](https://github.com/domcyrus/rustnet/blob/a850fed7293c0f5f8dba402afb42b3fe35c42c9d/SECURITY.md) — upstream threat model, privilege and sandbox provisions.
7. [Profiling guide](https://github.com/domcyrus/rustnet/blob/a850fed7293c0f5f8dba402afb42b3fe35c42c9d/PROFILING.md) — measurement scope and limitations.

**Disposition:** retain as prior art; optional isolated evaluation after owner/architecture approval. Do not add RustNet to the implementation queue or alter the current security/failover gates on the basis of this note.
