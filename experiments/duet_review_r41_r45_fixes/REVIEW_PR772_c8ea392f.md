# Duet review: PR 772 at c8ea392f (Rust Stage 1: S1 admission)
Head checked with gh api at start and end: c8ea392f4b71396f6a6094b681e7cbcfe7afb00b.
Codex: latest verdict is at 2a9a278d (APPROVE, older head). None at c8ea392f.

## Verdict: APPROVE (one note)

## Earlier finding
- F1 at a5b4984c (nothing tested the kept 2 MiB window check): FIXED, shown by run.
  New test `records_beyond_the_window_are_refused_without_a_frame` (5.9 MiB backlog, every flush frame damaged).
  Duet mutant "window check off" (`valid_record_after(...)` replaced by `None`): that test FAILS, the other 15 recovery tests pass.
  Window 8 MiB: fails. Window 1 GiB: fails.

## Note (not blocking)
- N1: a window of 2 x MAX_FLUSH (4 MiB) passes all 16 recovery tests. The test shows the check exists, not that it is 2 MiB.
  A case with valid records just past end + 2 MiB (and not past 4 MiB) would pin the size. Run: probes/772_window_mutants.log.

## Ran (counts)
- `SNC_REQUIRE_DIRECT=1 cargo test --release`: 144 passed, 0 failed (probes/c8ea392f_suite.log).
- Differential vs C++ snc_server (seed 1, all ignored tests): 5/5 pass. Cross-engine vs xengine: 6/6 pass (probes/c8ea392f_xengine.log).
- 4 window mutants x recovery tests (probes/772_window_mutants.sh, .log).
C++ built Release from the same C++ tree (772 and 773 C++ sources identical).

## Not run
clippy/fmt; differential seeds 2 and 3; ring test at this head (ran at 773, which contains this head); Python process tests;
dm-log-writes durability; Duet's C2 case (record damage + later frames damaged) was not rerun as such, only the PR's sibling case and the mutants.
