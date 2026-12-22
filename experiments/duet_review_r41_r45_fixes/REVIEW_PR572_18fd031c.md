# Duet review: PR #572 (AFR-D-02 slice 1, HeaderFirst and B.4) at 89e2f83e

- Head: `89e2f83e38fdb38583f9d958813789804edcf577`, base `2dacc5ea`. Rechecked: unchanged, open.
- Codex: HOLD at this head (19:14 UTC), with two blockers and a wording fix. We reproduce both blockers in the full
  engine.
- Build: this head, on the 4-CPU container. `test_afr_r33` passes in full (exit 0) and `test_spare_take` passes 3 of 3.

## Verdict: HOLD at 89e2f83e (agrees with Codex)

## H-1: a taken spare with records can still be lost silently (CONFIRMED, end to end)

- `spare_taken_for` looks for a record only at block 1, within 4 KiB. A spare with a zero header and a zero first
  data block, but valid records after them, is classed as never taken. The start then exits 0 without those records.
- Our probe (`probes/pr572/README.md`): a 6000-create directory. Its newest segment is renamed back to `spare.tmp`
  and the first 2 or 3 blocks are zeroed. The start exits 0 with no message, and the next restart counts **5865 of
  6000** accounts, so 135 acknowledged creates are gone. With only the header block zeroed, it refuses as intended.
- How to reach it (INFERRED): under this PR's own take order it needs faults: the header write lost after its
  sync, plus the first record blocks. But it is exactly the PR's open item 1. A format-1 binary that crashed
  mid-take, after the combined header and first-flush write was lost, leaves a zero header, zero first-flush blocks
  and later records. The PR says B.4 refuses that state. It refuses only when the first flush was a single block.
  So the AFR-R-50 row's "FIXED" and the upgrade claim are both too strong.
- Codex found this first (records larger than one block at block 1, and a record at 8192). We reproduced its
  effect in the full engine after reading its comment.
- Fix direction (agree with Codex): refuse on any nonzero data behind an invalid header, scanning the whole file or
  up to a stated bound. The preparer must never unlink such a spare.

## H-2: a name collision is found after another stream was already adopted (CONFIRMED, found independently)

- Our probe: two streams. Stream 0 has a valid lost-rename spare; stream 1's spare names an existing segment. The
  start aborts with "adopt WAL spare failed", but stream 0's spare has already been renamed. This contradicts the
  PR's "a refusal in one stream leaves every stream's files untouched", and Codex's classify-before-touch note on
  #553.
- We ran this probe before reading Codex's comment; Codex reports the same thing. Fix: check that the destination
  does not exist (and fail on lookup errors) inside the read-only pass.

## What holds (CONFIRMED by mutants; each caught by the PR's tests)

- Records-behind-no-header unlinked again (the old behaviour): T25 fails.
- One pass instead of classify-then-adopt: T26 fails.
- Adopt with plain `rename` (overwrites): T25 fails.
- Another stream's header accepted: T25 fails.
- Never adopt: T24 fails.
- The HeaderFirst order in `take_spare` reads right (header, sync, `RENAME_NOREPLACE`, directory fsync, then
  records). The PR says ordering mutants are not caught without a block-level write log, and we did not test them.

## Notes (not holds)

- Agree with Codex's wording fix: `write_all_sync` is `pwrite` then `fdatasync`, not `RWF_DSYNC`.
- INFERRED, not measured: each rollover now does a 4 KiB `fdatasync` and a directory fsync on the shard thread,
  where it used to do one rename. `rollover_us_max` is tracked but not exposed. A number from the R640 would show
  whether that matters at 64 MiB segments.
- The AFR-R-51 row is accurate and closes our #565 N-2.

## Re-review at 18fd031c (2026-12-22 19:35 UTC)

- Head moved to `18fd031c`: one commit on top of 89e2f83e, answering Codex's two blockers and its wording note.
  Codex has no verdict on 18fd031c yet.
- **H-1 fixed (CONFIRMED by our probes on 18fd031c):** with the header block, or 2 or 3 blocks, zeroed, the start
  now refuses with "WAL spare holds data but no valid header". It used to exit 0 with 135 of 6000 creates gone.
  A single stray byte 48 MiB into an otherwise zero 64 MiB spare is refused too. The upgrade claim now holds:
  a format-1 lost first write refuses.
- **H-2 fixed (CONFIRMED by probe):** stream 1's spare naming an existing segment now refuses in the read-only
  pass ("WAL spare names an existing segment"), and stream 0's spare stays unadopted.
- Wording: the AFR-R-50 row now says `pwrite` then `fdatasync`.
- Full `test_afr_r33` passes (exit 0).
- Mutants: going back to the block-1-only record check fails T25. Removing the destination check from the
  read-only pass fails T25.
- **Ours, a gap:** the scan cut off after its first MiB still passes the PR's tests, because every test spare is
  at most 1 MiB. Our 48 MiB probe shows the real code scans the whole file, but no test pins that. A T25 case with
  a byte past 1 MiB would.
- Cost (CONFIRMED on this container): ext4 answers `SEEK_DATA` on a fallocated 64 MiB spare with ENXIO, so an
  untaken spare costs no reads. On a filesystem without `SEEK_DATA`, every start reads each stream's whole spare.
  INFERRED: 64 MiB per stream.
- **Verdict at 18fd031c: APPROVE**, with the notes above and the earlier ones (the rollover sync cost on the shard
  thread is still unmeasured).
