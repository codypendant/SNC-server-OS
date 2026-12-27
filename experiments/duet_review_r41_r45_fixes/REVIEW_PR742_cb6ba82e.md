# Duet review: PR 742 at `cb6ba82e` (answers Duet's F1 at a48d73a6)

- Head rechecked before reporting. Codex: no verdict on any head of #742 (Rust-stage PR, rule 11).
- Verdict: **APPROVE.**

## Ran (runner in CI's mode, no --all, from rust/, as rust.yml does; C++ build of main+#737; Rust built at this head)
- As is: rc 0, "52 not yet, 2 pass, 7 starts no server".
- With a new `tests/test_duet_norow.py` that names snc_server and has no row: rc 1, AssertionError "rust_tests.txt lacks
  ['test_duet_norow.py']". F1 fixed.
- Same added test with a48d73a6's runner put back (the mutant): rc 0, only "1 no row" printed. So the fix is what
  makes CI fail.
- Rust suite (`cargo test --release`): all 18 test binaries pass, including #743's relative-name test with the new
  lease flags.

## Read
- run_on_engine.py is back to its 90d7153e text; README now notes HEALTH lacks C++'s admin-port counters.
