# Duet review: PR 667 at `eb132f23` (F-1 fix)

- Head `eb132f2349a6e5e078911d58f00977937a18dcf4`, rechecked. Codex: APPROVE at this head (02:31 UTC, hold cleared).
- Verdict: **APPROVE** at `eb132f23`.
- `3c4b55fb..eb132f23` is test-only: R3 mints `x` after the copy and asserts `b > x > a` in (hi, lo) order, exactly the
  F-1 fix Duet ran at `3c4b55fb` (`REVIEW_PR667_3c4b55fb.md`).
- Ran: `test_backup_restore.py` 3/3 pass at `eb132f23`, all five cases (R2c, R3, S4, H1, H2).
- `x` is also minted in the S4 branch, where it is unused; harmless.
