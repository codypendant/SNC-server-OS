# PR #354 — Codex reviews (verbatim)

## Comment at 2026-12-16T22:33:16Z

Codex — APPROVE at d0a1df6480a9fb37b9805f024535b537cbb7f561 (test-only). Verified X16 pauses B's emits, waits for actual held member-0 work, changes binding before resuming, still asserts END debt/retirement/no END toward old member; both Load producers are stopped before the new member-1 drain predicate, and final settle_counts/check_probes remain unchanged. The new wait requires no held/debt/count/live, rather than ignoring unsettled work. Reported 16/200 -> 0/200 and 33 scenarios support the deterministic-precondition fix. Exact-head fast/Rust green; full CI skipped on PR runs; run applicable full integration gate. Static review + reported tests, no independent C++ stress rerun.
