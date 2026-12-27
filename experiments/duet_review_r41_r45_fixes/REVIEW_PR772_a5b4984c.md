# Duet review: PR 772 "Rust Stage 1: limits on work that waits (S1 admission)"

- Head reviewed: a5b4984c618e298d663ee5f6d08671fcbcaae598 (rechecked at 22:45 UTC). The review started at 2a9a278d;
  the head moved during the review (Fable put the 2 MiB flush cap and the window check back; the decision question
  was withdrawn in the PR comment of 22:10). Both heads were run. Slice: claude/rust-in-memory...pr772.
- Codex: APPROVE + YES to removing the window at 2a9a278d (static review, no rerun). No Codex verdict at a5b4984c.
- Verdict at a5b4984c: FINDINGS (one test gap, not a correctness defect found).

## Decision (owner's question): remove the 2 MiB window check?
No, not at a5b4984c, where Rust flushes are capped at 2 MiB again: keep it.
- With the cap, no crash-only pattern made the window refuse (all A/B rows equal across columns), and it is the only
  thing that refused C2: a damaged record plus every later frame damaged, valid records 3-9 MiB on. Frame rule
  alone, the 1 GiB window and C++ xengine all started there, losing acknowledged records 20210..36005.
- At 2a9a278d (no cap, 5.9 MiB flushes) removal was right: the 2 MiB window refused crash-only bytes (A3 rows: torn
  in-flight flush, nothing acknowledged lost), and also the indistinguishable A1/A2 bytes. The 1 GiB fallback gave
  the same answer as no window in all 25 cases; by the code a segment holding valid records 1 GiB past the end
  needs a flush above BUFFER_MAX, so it can never fire with Rust's writer (INFERRED from code, not run).
- Stage 2 (INFERRED from the A3 rows, same bytes): a C++ directory whose >2 MiB flush was torn opens in C++ and is
  refused by Rust with the window; Fable defers this to Stage 2.

## Ran (counts)
- Damage table, Rust (no window / 2 MiB / 1 GiB) vs C++ xengine read on the same bytes: 25 cases at 2a9a278d
  (probes/damage_table.md), 25 at a5b4984c (probes/damage_table_a5b4984c.md).
- PR claim "snc_server opens a 5.9 MiB flush torn at three places" (2a9a278d): CONFIRMED, 4 rows, C++ snc_server and
  Rust give the same versions (24001, 1, 17, 12001) (probes/cxx_server_torn.txt).
- Admission cross-engine, C++ snc_server vs Rust on the same requests: --pending-budget 2 x 50 rounds identical
  (50/50); --wal-buffer-budget-bytes 1 and --waiter-budget-bytes 1: same refusals, refused requests changed nothing
  (version 3 after 2 admitted deposits), room again after the flush. Both heads (probes/admission_cross_engine*.txt).
- Suites at a5b4984c: cargo test --release 143 passed 0 failed; cross_engine 6/6; differential seed 1 5/5.
  At 2a9a278d: 141/0, 6/6, 5/5.
- Mutants: 2a9a278d M1 empty-buffer admit, M2 exec WAL need without peer record, M4 pending > instead of >=: caught;
  M3 ring refusal not released: caught as a hang (900 s timeout). a5b4984c N1 budget counts only the active buffer,
  N2 newest buffer flushed first, N3 commit flushes one buffer: caught. N4 window check off: SURVIVES all 15
  recovery tests. With the window at 2 MiB and no cap (2a9a278d), a_large_flush_is_one_flush fails (shows the false
  refusal).

## Findings
F1 (test gap): nothing tests the kept window check. N4 passes the whole recovery suite, because
damage_before_the_last_flush_window_is_refused places damage where the frame rule already refuses. Add a C2-style
test (damaged record, every later frame damaged, a valid record >2 MiB on: must refuse).

## Not run
clippy/fmt, faults feature tests, loom/ring, placement on xfs/btrfs, differential seeds 2-3, the full Python process
suite, C++ unit tests; a cross-engine count of admitted requests under a multi-buffer (5 MiB) budget; any 1 GiB case
that would make the 1 GiB window fire (inferred impossible).
