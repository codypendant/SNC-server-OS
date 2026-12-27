# Duet review: PR 743 at `7e41aa94` (answers Duet's D1 at 345bdc8b)

- Head rechecked before reporting. Codex: no verdict on any head of #743. (Rust-stage PR: Duet only, queue rule 11.)
- Verdict: **APPROVE.**

## Ran
- Rust suite (`cargo test --release`): all pass, no failures.
- Cross-engine tests with C++ `xengine` (from a C++ build of main + #737): 6/6 pass, incl. the new
  `cxx_reads_what_rust_logs_after_a_group_cut_off`.
- Duet's probe `probes/batch4_1227/torn_group.py` on the shared torn-group vector: at 345bdc8b Rust wrote segment
  `...0003.wal` and C++ refused the directory ("WAL gap before segment"); at 7e41aa94 Rust writes `...0004.wal` and the
  C++ reader reads the directory (exit 0). D1 fixed.
- Mutant: the new `expected = lsn;` in `wal::scan` removed: the new cross-engine test fails (cross_engine.rs:152).
  Caught; restored.

## Read
- `torn_group_ends_the_log` now asserts 4 (was 3), so the test pins the C++ behavior, not the old difference.
- The damage cases F2a/F2b are a documented limit and match C++ snc_server (Duet's runs at 345bdc8b). A spare.tmp
  that holds anything is refused, stricter than C++; taking it over is a Stage 2 ledger row.

## Not run
- clippy, the faults feature, the differential test, C++ snc_server itself at this head.
