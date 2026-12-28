# Duet review of #805 at f70afd1f (READ, 2026-12-28 ~16:50 UTC)
Head contains main 1d64ba9b. Stage 1 recounted: 252 rows, 176 yes, 52 partial, 24 no (matches the PR's comment).
Earlier hold points (2e4cf217): F2 contract.conn_set.pipelined-batch is now tested by #816's c13 on both servers (Duet ran c13
on both in REVIEW_PR816_2137f526.md): fixed. F4 refuse.engine.a-superblock-copy-in-is-missing is now Stage 2: fixed.
ring_slots / overflow_limit are yes on #816's c13; Duet's C++ mutants of both were caught: fine. idle_spin_us stays partial.
New finding F6 (HOLD): the list's own rule says "a number that was only read in both sources is partial", and
rust/tests/numbers.rs says of itself "Limits, defaults and waits that no shared test measures". Yet these rows turned yes since
2e4cf217 with no measuring test found (searched tests/*.py and rust/tests outside numbers.rs for each value):
- config.pending_budget (131072), config.wal_segment_bytes and default.storage.segment_bytes (64 MiB),
  config.wal_buffer_budget_bytes (30 MiB): numbers.rs only;
- config.io_fence_wait_ms (120 s): numbers.rs, plus a Rust-only test at 50 ms;
- default.control.wait_ms (5000): numbers.rs only; config.group_commit_us: test column "none";
- const.conn_set.kOutSoft: numbers.rs and Rust's own constant in conn.rs.
Inferred: a test elsewhere could measure one of these; the PR names none. With these as partial, Stage 1 is about 168 yes.
Codex: no verdict at f70afd1f. Verdict: HOLD, small: mark these partial or name the test that measures each.

## At cfd0ddf0 (READ, 2026-12-28 ~17:30 UTC): still HOLD
Since f70afd1f: cd210ae9, 94013b8b, 8c8e036e, cfd0ddf0 move rows back to partial after independent reviewers' holds; Stage 1 is
now 157 yes, 67 partial, 25 no. None of F6's rows changed: config.pending_budget, config.wal_segment_bytes,
default.storage.segment_bytes, config.wal_buffer_budget_bytes, config.io_fence_wait_ms, default.control.wait_ms,
config.group_commit_us and const.conn_set.kOutSoft still read yes with only numbers.rs (or no test) behind them. Codex: none.
