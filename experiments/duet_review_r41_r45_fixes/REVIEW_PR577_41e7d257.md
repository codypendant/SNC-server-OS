# Duet review: PR #577 (AFR-D-02 slice 2: format 2, flush frames, end-of-log rule) at 41e7d257

- Heads: first `54f556e1`. Current `41e7d257`, one commit on top, after Codex's HOLD at 54f556e1 (22:08 UTC).
  Rechecked: 41e7d257, open.
- Codex: HOLD at 54f556e1. No verdict at 41e7d257 when this was written.
- CI at 41e7d257 when checked: Rust core and differential passed; fast tests and TLS tests still running.

## Verdict: APPROVE at 41e7d257

## Concession

- Codex's hole at 54f556e1 is real, and our review of 54f556e1 had not found it. We had run the PR's mutants and
  our D-02 probe, but did not attack where the end-of-log search starts.
- The hole: the walk can read a zeroed rest of the previous flush as padding, step over the next flush's opening
  frame, and stop at its torn record. The search then began past the only proof, so acknowledged records were lost
  with exit 0.

## The fix at 41e7d257 (CONFIRMED by reading and runs)

- `refuse_lost_flushes` now searches the whole segment from block 1. The guards are unchanged: nonce,
  `last >= first`, `first > e`, sync only.
- Frames of applied flushes always have `first < e`, so searching the walked region cannot raise a false refusal
  (INFERRED from the one-flush-in-flight rule).
- **Built against 54f556e1's source:** the new test file fails at T28's new case (line 1299: the start did not
  abort). On 41e7d257 the full `test_afr_r33` passes (exit 0), T28-T33 included.

## Our D-02 probe (walloss2.py: the same probe, skipping frames when it picks a record to damage)

| Damage | main 238f2975 | PR 577 (54f556e1 and 41e7d257) |
|---|---|---|
| flip mid-file | 11/20 acknowledged lost, exit 0 | refused: "acknowledged WAL records missing from LSN 11" |
| zero a block mid-file | 11/20 lost, exit 0 | refused |
| 700 deposits, flip 2.7 MiB back | 696 lost, exit 0 | refused (run at 54f556e1) |
| flip in the newest flush | 1/20 lost, exit 0 | 1/20 lost, exit 0: residual U-a, as stated |

## Mutants (CONFIRMED at 54f556e1; each caught by the PR's tests)

- Rule removed: fails.
- `>` changed to `>=`: fails.
- Nonce check off: fails.
- Ours, rule only on older segments: fails.
- Ours, rule searches only 8 KiB past the walk's end: passed at 54f556e1, because no test has a damaged flush
  larger than a few KiB; the flushes in these tests are single-record. At 41e7d257 the search covers the whole
  segment, so the distance no longer matters.

## Notes (not holds)

- N-1: the Rust reader has the same bug, and Fable says its fix waits for slice 4. Until then, a Rust core reading
  a C++ format-2 directory applies no end-of-log rule at all (it skips frames). Rust directories are test data
  only, so this is low risk, but the Rust side of D02-1 is open until slice 4 merges.
- N-2 (INFERRED, not measured): every recovery now searches every scanned segment end to end at an 8-byte stride,
  about 8M steps per 64 MiB segment. That is cheap per segment, but it grows with the segments kept since the last
  checkpoint.
- N-3: the U-a residual is unchanged (newest flush lost silently on a single copy), as the PR states. Our probe
  still loses 1 of 20 there.
- N-4: format 1 refuses by name and `SNCREPL4`/`SNCSEED4` keep mixed versions apart. A rolling upgrade of a
  replicated group is therefore impossible; any upgrade needs a reseed. That is consistent with D02-1 ("format-1
  directories are not carried forward").
