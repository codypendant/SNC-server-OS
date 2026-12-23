# Duet review: PR #581 (test_wal_write_cap holds completions) at 94135faa

- Head: `94135faadc3a88d5e98d2beeca7503562720b240`, base `7ea25847` (#579 merged). Rechecked: unchanged, open.
- Codex: APPROVE at this head (01:40 UTC).
- CI at this head: fast tests, TLS tests, and Rust core plus differential all passed.

## Verdict: APPROVE at 94135faa

This closes our #579 note: the CI test could not catch a flush published before all its writes completed.

## Checked (CONFIRMED by runs on this container, native io_uring runtime)

- The test passes 3 of 3.
- `nm` shows `__wrap_` for the mangled `snc::sri_write`.
- The wrap cannot silently drop away. The wrapper calls `__real_<name>`, so a signature change fails the link,
  and without delivery `g_durable` never becomes true and the test fails.
- Early-publish mutant (the early return in `flush_done` disabled): fails 3 of 3 at line 50, "durable_lsn == 0".
- Ours: publishing once any full 2 MiB chunk has completed fails 2 of 2 at line 50.

## Notes (not holds)

- Completions are delivered in one order only, last first. A bug tied to the first-issued write would be
  delivered last and pass. We tried a chunk-size-based mutant and it was caught. A second run delivering in issue
  order would close the rest cheaply.
- As the PR says, the short-completion and EIO fail-stop paths are still not in CI. They need a child process.
