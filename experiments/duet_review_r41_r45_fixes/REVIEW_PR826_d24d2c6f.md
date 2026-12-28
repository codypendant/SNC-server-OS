# Duet review of #826 at d24d2c6f (2026-12-28 ~19:50 UTC)
Docs and list only (rust/parity/behaviors.tsv, docs/RUST_BEHAVIOR_LIST.md). Four rows partial -> yes on #822's tests, now in main
(#805 and #822 merged): config.wal_segment_bytes and default.storage.segment_bytes (c15; Duet's 63 MiB C++ version caught),
config.pending_budget (c15; Duet's 131,073 C++ version caught), contract.conn_set.bad-frame-closes (c6: lengths 0, 47, max+1,
2^32-1, the two deposits before each counted; read in the test, line 878-887). kOutSoft and output-soft-limit stay partial, as
Duet's 1.125 MiB finding requires.
Ran: test_extract.py ok; extract.py 2710 rows, 0 problems; Stage 1 recount 152 yes, 72 partial, 25 no (matches the PR).
Low: the `test` column of these rows still names C++ test files, not test_server_cli.py.
Codex: none. Verdict: APPROVE d24d2c6f.
