# Duet review of #822 at c4942a4d (2026-12-28 ~19:00 UTC)
Tests only: tests/test_server_cli.py (new c15; c6 also checks requests before a bad frame take effect; c14 gets its own port).
Answers three of the eight numbers in Duet's #805 F6. Codex: no verdict.
Ran (Release): test_server_cli.py on C++ 2/2 pass, on Rust (run_on_engine) 2/2 pass.
Wrong C++ versions (the PR built only Rust ones), full file on snc_server:
- pending_budget 131073: caught (131,073 OK, 18,927 refused)
- segment 63 MiB: caught
- kOutSoft 0.75 MiB: caught; kOutSoft 1.25 MiB: caught
- kOutSoft 1.125 MiB: not caught - the PR says the soft limit is bounded between 1 and 1.25 MiB, not exact
Verdict: APPROVE c4942a4d. #805 still needs its other five F6 rows (wal_buffer_budget_bytes, group_commit_us, io_fence_wait_ms,
control wait_ms, kOutHard as named by the PR) marked partial, and the three measured here naming c15.
