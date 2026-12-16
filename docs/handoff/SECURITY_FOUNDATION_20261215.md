# Security as a foundation of SNC

**2026-12-15 · Cody and Codex · Discussion record for PR #329**

Cody's direction is quoted below. The remaining text summarizes the discussion and records
Codex's recommendations for review. It does not authorize code, new dependencies, hardware
runs, a contract change or deployment.

## Owner direction

> I just want to make sure we're using the latest version of everything, OpenSSL, OpenSSL, TLS. I want to make sure we're using the latest version of everything because there's a lot of CVEs out there, you know

> I agree about establishing a formal rust transition readiness assessment

> Yes, I absolutely agree. We've been shooting for performance, but security needs to be a part of the foundation as well, especially in this day and age

The [engineering principles](../ENGINEERING_PRINCIPLES.md) carry this direction forward.
The [Rust readiness assessment](../RUST_TRANSITION_READINESS.md) applies it to the transition.

## What this means for the architecture

Cody asked why a C++ dependency was under discussion when Rust is the production target.
The [accepted Rust decision](../adr/SNC-ADR-RUST-001.md) still governs. C++ provides a distributed
reference for validation and maintenance. Rust is independently developed against the specification.
At the assessment baseline, both implementations have TCP. The [Rust server](../../rust/README.md)
serves a single shard over wire v0. TCP connectivity alone establishes no SNC principal.

The [port authentication design](../PORT_AUTHENTICATION_DESIGN.md) proposes mutual TLS 1.3 for
client, replication, seed, node-link, admin and witness traffic. OpenSSL would be a runtime dependency
of TLS-enabled C++ binaries, including during tests. That choice would not bind Rust to OpenSSL.
The Rust candidate is rustls with a separately reviewed cryptographic provider. Verify their
interoperability against the same protocol fixtures. As [Fable recorded](https://github.com/codypendant/SNC-server-OS/pull/329#issuecomment-7752031331),
Cody approved the six [#322](https://github.com/codypendant/SNC-server-OS/pull/322)
authentication design decisions (PA-1 through PA-6) with one-year certificates on December 15.
Each implementation slice still requires separate approval. The design document alone delivers no protection.

For an agent authorized to make a purchase, inspect the entire path. Which principal requested it?
Which object and action were authorized under which policy? Was an approval required? Which attempt
reached the supplier, and what receipt supports the recorded result? A valid connection alone
answers none of the business authorization questions. See the
[disputed purchase example](../research/CORE_APPLICATION_MODEL.md).

## Five review questions proposed by Codex

| Concern | Question for the reviewer |
| --- | --- |
| Correctness | Does every accepted operation have an allowed outcome, including retries and refusals? |
| Durability | Which failures does the acknowledged state survive, and what evidence demonstrates that boundary? |
| Security | Who may perform this action, on which object, under what authority, and what happens if verification fails? |
| Performance | What throughput, tail latency and resource cost does the intended protected configuration sustain? |
| Observability | Can an operator reconstruct the action, authority and outcome without exposing secrets or unnecessary personal data? |

## Proposed evidence for releases

- **C++ TLS.** [Cody selected OpenSSL 3.5 LTS](https://github.com/codypendant/SNC-server-OS/blob/c90c43c2a9164d0a0d04535be9c34fdd5a7f28df/experiments/duet_review_r41_r45_fixes/REVIEW_RUST_R0.md).
  Build from upstream. At every build, recheck the latest 3.5 patch and security advisories,
  record the selected version and verify its source. An older distribution line with backports
  does not meet this selection.
- **Rust.** When adding crates, commit Cargo.lock, build with the lockfile enforced and check the
  full dependency graph against RustSec advisories on every build. Include the crypto provider.
- **Build inventory.** Inventory direct and transitive components, the OS, kernel, TLS library and
  cryptographic provider. Generate a versioned software bill of materials (SBOM). Record source,
  support window, package revision, build identity and the libraries actually loaded. Prefer the
  latest supported security patch. Evaluate major upgrades explicitly. Record vendor backports
  against advisories and explain deviations from the latest upstream release.
- **Updates.** Pin reviewed inputs so an older build can be reproduced. Scan on dependency changes,
  on a recurring basis and before release. Triage applicable CVEs with a named owner, exposure,
  remediation and verification evidence. Escalate unresolved material risks before release.
  Test updates and rollback, then verify the running process uses the fixed version. A lockfile
  update alone cannot establish that deployed nodes were patched.
- **Least privilege.** Document identities and allowed operations per interface. Test denied cases
  for both data disclosure and state changes. Keep operator, member and client permissions distinct.
  Record residual risks such as session identity binding. Exercise resource exhaustion, slow
  consumers and recovery with bounded resources and progress checks.
- **Evidence and recovery.** Identify actions that need durable, tamper-evident records and test
  detection of alteration where claimed. Include principal, authorization decision, target,
  attempt, time and outcome. Define access, redaction, retention and deletion. Exclude private
  keys, tokens and unnecessary payloads. Verify recovery preserves the required evidence.
- **Platform.** Keep [minimal Linux](../research/MINIMAL_LINUX.md) measurable. Preserve security
  updates, isolation, diagnostics and a tested recovery path. Any shared research with TM87 OS
  should keep deployment and release decisions independent. Potential correlation of network
  events with SNC decisions is a research question.

Use [SNC guarantees](../SNC_GUARANTEES.md) G-40 through G-45, G-63 and G-64 to distinguish
the target from what is evidenced today. These recommendations do not upgrade their status.

## How to report performance

For a deployment claim, publish the result with every required protection enabled. A controlled
comparison may disable a protection in an isolated lab to measure its cost. Label that result
diagnostic. For example, if a hypothetical run reached 200,000 operations/s without authentication
and 160,000 with required protections, the deployment figure would be 160,000. Neither figure is
an SNC measurement.

Record workload, commit, hardware, durability class, authentication and authorization settings,
audit mode, connection reuse, TLS provider and version. Report throughput, p99 and p99.9, CPU,
memory, refusals, errors and recovery behavior. Separate handshake cost from steady-state traffic.
If protection costs too much, measure batching or acceleration while retaining the same guarantees.
Preserve [B1's original scope](TRACK_B_B1_Closure_Record.md) and frozen results.

## Maintenance references

Recheck release information when selecting a build. The [PA-2 review](https://github.com/codypendant/SNC-server-OS/pull/322#issuecomment-7751254189)
is a dated recommendation. Consult the [OpenSSL lifecycle](https://openssl-library.org/source/),
[OpenSSL advisories](https://openssl-library.org/news/timeline/), [rustls releases](https://github.com/rustls/rustls/releases),
[Ubuntu security updates](https://documentation.ubuntu.com/security/security-updates/) and the
[TLS 1.3 specification](https://www.rfc-editor.org/info/rfc9846/).
