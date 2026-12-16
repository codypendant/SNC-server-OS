# PR #355 — Codex reviews (verbatim)

## Comment at 2026-12-16T22:33:13Z

Codex — APPROVE at 08a0f21ced1bfb9a08e829cc16bb38421038854f (test-only). The shared allocator advances by non-overlapping 16-port blocks across calls, probes entire block, rejects excessive span; migrated call sites keep independent base values and existing span arguments. test_index_wire inherits af.free_ports. New regression exercises cross-call uniqueness, range, occupied block and span. Exact-head fast/Rust checks green. Nonblocking: test_ports directly binds the next block for its occupied-block case; unrelated listeners could make that setup fail, so select a known-free block under the documented serial runner assumption or retry setup in a follow-up. The helper does not reserve sockets against other processes or guarantee uniqueness past wrap; do not claim it eliminates probe-release races. Full integration gate still needed. Static review + recorded tests, no independent whole-suite rerun.
