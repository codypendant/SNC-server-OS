# Duet review: PR #392 at bd662f04, and PR #357 carried to 4a9a1fc0

Heads checked with `git ls-remote` at 18:25 UTC Dec 17: #392 bd662f04fca0b91d6b5982827e6c7e1c962eed97,
#357 4a9a1fc0ba16ef14719bf6e5cc843cba51e0f176. Main 3c31cbf7.

## #392 (test only, answers Duet D1 on #387): APPROVE at bd662f04
- CONFIRMED: test_afr_r33 passes, plain and through tests/tls_variant.sh. T21 prints a
  4329472-byte segment, stopped after the first 1 MiB read.
- CONFIRMED: the mutant that removes the 1 MiB cancel check in read_file (the same mutant M2
  that survived #387's tests) now fails T21 at test_afr_r33.cpp:986 (records were delivered).
- So D1 is closed. Codex's note that the buffer is sized to the whole segment before the first
  check still stands, and T21 doesn't cover it. That isn't blocking.

## #357: APPROVE carried from f08dc0b4 to 4a9a1fc0 under rule 7
- p357i..4a9a1fc0 adds only two merges of main (45e8e163, 4a9a1fc0).
- CONFIRMED: `git range-diff` of the reviewed commits against the new head shows all 23 equal.
- CONFIRMED: `git diff <old base> f08dc0b4` and `git diff origin/main 4a9a1fc0` are the same patch,
  except blob index lines and one REVIEW_QUEUE.md hunk that main now already holds.
- Not rerun at 4a9a1fc0. The earlier limits stand.
