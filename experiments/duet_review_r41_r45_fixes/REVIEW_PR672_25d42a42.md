# Duet review: PR 672 at `25d42a42` (register rows brought up to date with main `ce9e440`; docs only)

- Head `25d42a427627942ebe71c2ddeb2b00e83b73c9f1`, rechecked. Codex: no verdict when written.
- Verdict: **APPROVE** at `25d42a42`.

## Ran
- AFR-R-02, the one claim the row says no test covers: `probes/r02_672/unknown_type.diff` (a probe added to
  `test_afr_r33.cpp`, not committed upstream) sets `rec_type = 9` on the first record of a flush and rewrites its
  CRC. 3/3 runs: in a middle flush the start refuses with "acknowledged WAL records missing from LSN ..."; in the
  newest flush the start succeeds with 19 of 20 acknowledged accounts. Both match the row (fixed except at the newest
  flush, where it is the R-01 residual: silent loss).

## Read against `ce9e440`
- `check_record` accepts only types 1, 2, 3, 5 (`wal_format.cpp:56`).
- R-32: `decode_slot` throws on another format with a valid CRC (`storage.cpp:465-468`); WAL `storage.cpp:1012-1014`.
- R-54: EINVAL reopens buffered with no log at `storage.cpp:1154-1159` and `:1418-1420`, Rust `wal.rs` 421; WAL
  writes pass `cfg_.sync` as RWF_DSYNC (`storage.cpp:1303`, `runtime.cpp:213`), so "keep RWF_DSYNC" holds when sync is
  on (not with `wal_sync=none`).
- Counts: 55 R rows, 65 G, 15 D in the file, as the new count line says.
