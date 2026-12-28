# Duet review: PR #791 at 6321aed1 (Rust Stage 1: misbehaving clients, a new directory's damaged io_fence)

Head checked with gh api at start and end (03:01 UTC 12-28): 6321aed1ba6228618cee69a37655f6b49f2641dd, open.
Codex: no "Codex independent review at" comment on #791, no PR review.
Slice reviewed: `git diff origin/pr784 origin/pr791` (pr784 = d0a46275, ancestor of the head). The head does NOT merge main;
it holds a merge of 784 (d359619f) and five own commits: 650b9251 (items 1 and 4, not in the list I was given),
389adc4c, 7f9ef95a, 9814fc14, 6321aed1. 7 files, +157/-8.
GitHub: mergeable_state "dirty" (the whole stack conflicts with main 94211f39); no check runs on this head.

## Verdict: APPROVE 6321aed1 (notes N1 to N3, none blocks)

## Ran (all at this head; C++ Release with OpenSSL 3.5.10; C++ src/include/tools identical to main 94211f39)
- fmt ok; clippy -D warnings with and without `faults`: clean.
- SNC_REQUIRE_DIRECT=1 cargo test --release: 149 passed, 0 failed, 24 ignored. faults (placement, init_crash, server): 17/17.
- cross_engine --ignored 6/6; ring --ignored 1/1; differential --ignored seeds 1, 2, 3: 10/10 each.
- Repeats: waiting_answers_leave_in_log_order 6/6, clients_that_misbehave 6/6.
- test_server_cli.py: C++ ok; Rust (run_on_engine) pass. Full run_on_engine on Rust: 8 pass, 47 not yet, 7 no server, 0 fail.
- Probe probes/p791_fence.py (log, results.json): 14 new-directory io_fence cases x (with/without --io-fence-adopt) = 28,
  each engine on a fresh copy; exit, last stderr line, files left. Rust 791 = C++ in 26/28 (errno text aside, README says it can
  differ): empty, 1 byte, 12 zeros, 13 bytes, bad CRC, bad magic, a directory, a dangling symlink, with lost+found, with empty wal/
  or wal/s000: all SIGABRT "damaged D/io_fence" (symlink: "not a regular file or directory") and nothing written. Rust 784 started
  on 24 of these and left io_fence.tmp in the directory case. The 2 that differ: a good io_fence plus an empty wal/s000: C++
  refuses (C13), Rust starts (listed in rust/README.md, unchanged by this PR).
- Mutants (probes/mut791.py, mut791_*.log, m*.log):
  caught: wal spare None (item 1: unit test + refusals test); fence_wait removed from start (item 2: test_server_cli c9);
  order reverted to push/take (item 5); partition `<` (ties out of arrival order); release `< answered`; OUT_HARD 16 MiB;
  refused_ring not counted; window 4 MiB (item 4: recovery.rs); get() ignoring the slot generation (Rust tests); OUT_SOFT
  1<<40, OUT_HARD 4 MiB and 2 MiB (Rust-only tests, see N1); Duet's surviving 784 N1 mutant (retry filter takes a 1-ID block):
  now caught by the new c10 line (probes/m14_lease_one_id.log).
  survived: sorted insert with release-all (equivalent: settle re-inserts what is not durable, in order).

## Read
- worker.rs/shard.rs ordering matches C++ Shard::defer/release_waiters (insert after equal LSNs, pop front while durable).
- Shard::start now calls fence_wait before create(); a second call later for an existing directory is harmless (same checks).

## Notes
- N1 (run): the shared test #3 does not pin the 1 MiB soft limit or the 8 MiB value: with OUT_SOFT 1<<40, or OUT_HARD 4 MiB or
  2 MiB, `clients_that_misbehave_are_treated_as_by_the_cxx_engine` still passes; the late reader is never near 8 MiB unsent
  (kernel buffers take it). Rust-only tests catch all three (tests/conn.rs a_client_that_does_not_read_is_held_back, ...;
  admission reads_behind_a_slow_commit...). So rows contract.conn_set.output-soft-limit and const.conn_set.kOutHard should cite
  those, not number 3. Only "more than the limit is closed" and refused_ring are pinned by #3.
- N2: rust/parity/behaviors.tsv is not changed here; the body's "rows this completes" are still no/partial at this head.
- N3: no CI on this head (conflicts with main); rule 12 needs a run on a head with main.

## Not run
XFS/btrfs placement, durability (dm-log-writes, c7), loom, bench, run_on_engine --all, TLS.
