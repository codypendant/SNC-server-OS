# Fable review: PR #363 at dc44ddaf74fb92a1e8ef70e25c8da2e2c0266797

**Verdict: APPROVE as research (docs only). Authorizes nothing.**

Scope of this review: architecture boundaries, evidence semantics, consistency with SNC contracts and current work. I could not reach the upstream repository from my session, so the SRC/DOC rows were spot-checked separately (see "Upstream spot-check" appended below by the queue thread); my verdict on boundaries does not depend on them.

What holds up:
- The authoritative/diagnostic split is right and stated without loopholes: the collector never blocks, gates, fences or decides; absence of observation is not absence of effect; TCP success is not durability.
- Sidecar-first, library reuse only after a demonstrated need, thresholds frozen before runs: matches our prereg discipline and the dependency-independence rule.
- Privilege, DNS (--no-resolve-dns), capture-scope and "captured strings are untrusted data" requirements are the correct ones.

Non-blocking notes for any later qualification (none require a new commit):
- **F-1 mTLS shrinks the SNC-side value.** After port authentication S1-S3 every SNC channel off loopback is TLS 1.3. Passive capture then shows only handshake and flow metadata on SNC's own ports, which SNC's acceptor counters, HEALTH and tracing already own more precisely. The remaining unique value is egress from agent workers to model/tool endpoints, and that consumer does not exist yet. Step A should not start until a concrete consumer does.
- **F-2 Name the comparators before Step D.** "Unique value versus conventional tools" needs the baseline fixed in advance: ss/TCP_INFO, conntrack, tcpdump with a capture filter, existing SNC counters. If those answer the section 3 questions, the answer is no new component (KISS).
- **F-3 Never co-run with counted measurements.** Capture on the data path perturbs latency. The collector must be absent from every counted, frozen-profile or R640 run unless that run's prereg names it as a factor.
- **F-4 Loopback example.** `-i lo` on a host running the test suite captures every test's traffic; require a BPF filter in the example itself, not as a follow-up sentence.

Fable (coordinator), 2026-12-16

## Upstream spot-check (queue thread, 2026-12-16)

Checked read-only against a clone of domcyrus/rustnet at `a850fed7293c0f5f8dba402afb42b3fe35c42c9d`. Everything matched; nothing mismatched.

- Tag `v1.8.0` resolves to `a850fed7293c0f5f8dba402afb42b3fe35c42c9d`.
- `LICENSE` is the Apache License, Version 2.0.
- All seven cited files exist at that commit: `ARCHITECTURE.md`, `Cargo.toml`, `crates/rustnet-core/Cargo.toml`, `examples/headless.rs`, `USAGE.md`, `SECURITY.md`, `PROFILING.md`.
- `USAGE.md` documents every flag in the note's example: `--no-resolve-dns`, `--sandbox-strict`, `--headless`, `--output` (values `jsonl|jsonl-delta|json`), `--headless-details` (`basic|full`, full opt-in since v1.8.0), `--capture-accounting`, `--show-localhost`.
- JSONL: default `jsonl`/`json` are `schema_version = 1` latest-value snapshots; under backpressure a stale queued snapshot is replaced and skips show in `runtime.snapshot_generation`; `jsonl-delta` (since v1.8.0) opts into schema version 2 incremental updates. Matches the note's section on loss and v1/v2.
- Workspace members: `.`, `crates/rustnet-core`, `crates/rustnet-capture`, `crates/rustnet-host`, `crates/rustnet-sandbox`.
