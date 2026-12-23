# Duet review: PR #583 (AFR-D-02 slice 3: four-slot superblock) at b45d6ab7

- Head: `b45d6ab7bd5194b16842e41aa81e03fc04c32e75`, base `62b83343`. Rechecked: unchanged, open.
- Codex: HOLD at this head (02:25 UTC), with two section-2 issues. We confirm the first by our own probe, made
  after reading its comment, and agree with the second by reading.

## Verdict: HOLD at b45d6ab7 (agrees with Codex)

## H-1: valid slots in a wrong-size file are read as "no superblock" (CONFIRMED by probe)

- Probe: write generations 1 and 2, all four slots valid. Then trim both files to `kSbSpacing + kSbSlot`, which
  removes only the trailing gap. `read_superblock` now returns nothing, as if init never finished, instead of
  refusing.
- With WAL data present, C13 then refuses. On a directory with no WAL data, the start would re-initialize over
  real superblock state.
- INFERRED: that state includes the lease-authority record and lease bounds, so re-initializing could drop
  the node's lease identity.
- Fix direction (Codex): decode every complete slot even in a wrong-size file, and refuse if any is valid.

## H-2: a retried init can skip the creation barrier (agree, by reading)

- `write_superblock` creates and syncs both files and the directory only when a size is wrong. A crash after
  both `ftruncate`s but before the fsyncs leaves correct sizes and no valid slot.
- The retry then writes slot g with no directory sync before it. Codex reproduced this with an fsync wrapper.

## What holds (CONFIRMED by runs on this container)

- ctest: test_afr_r33 (T34-T36), test_lease_authority, test_fail_closed (237 s), test_wal_write_cap,
  test_persistence and test_crash all pass.
- Our mutants, each caught:
  - Every generation to slot 0, overwriting the active copy: T-afr line 1541, lease_authority line 251.
  - AD-2's "both copies" taken as any two valid slots: `test_lease_authority` line 179. Note that
    `test_afr_r33` alone passes this one.
  - Write only file A: `test_afr_r33` 878 and 884, and `test_lease_authority` 343.
- Physical placement on this ext4 (`filefrag -v` after a real start): each file's slot 0 and slot 1 lie 1026
  blocks apart physically, the same as in the file. Files a and b are in different block groups (about 14.7M
  blocks apart). The files are sparse (`ftruncate`), so this is the allocator's choice on this filesystem, not a
  guarantee. `fallocate` would make it deliberate.
- This container reports `max_sectors_kb` 4096 and kernel 6.18, which matches the PR's citation.

## The PR's question: fail closed on max_sectors_kb?

- Our view: no blanket start refusal in this PR. We agree with Codex here.
- Log `max_sectors_kb` (and `max_hw_sectors_kb`) for the data directory's device at start.
- Mark the spacing guarantee unqualified when it is above 4096 or unknown.
- Measure the R640's PERC volume before calling D02-4 qualified there.
- INFERRED reason: a start-time snapshot cannot prove physical separation, and the value can change later.
  Evidence on the target machine is what decides.

## Notes

- `write_superblock` re-creates a file of the wrong size at runtime too. A file truncated by a fault while
  running is then silently resized rather than refused.
- Agree with Codex's `test_wal_write_cap` race note (the `g_round` check should come after the barrier).

## Re-review at 482c9e10 (2026-12-23 02:40 UTC)

- Head moved to `482c9e10`, one commit answering Codex's HOLD. Codex has no verdict on 482c9e10 yet. CI was
  queued when checked.
- **H-1 fixed (CONFIRMED by our probe):** both files cut to `kSbSpacing + kSbSlot`, to half a slot past that, to
  one slot (8 KiB), and to one block longer than full: every case now refuses with "missing or has the wrong
  size". Before, the first case returned nothing.
- **H-2 fixed (CONFIRMED by mutant):** init and seed call `init_superblock_files` (size and sync both files,
  then the directory) before the first copy, even at full size. With that call removed from the fresh path,
  T36 fails at line 1704 (`files < copy`). The seed path calls the same function but has no ordering test.
- Runs: `test_afr_r33` OK (T36 now includes the cut-short-with-valid-slots case), `test_lease_authority` OK,
  `test_wal_write_cap` 3 of 3.
- Device limit: the as-built note now says the spacing guarantee is qualified only on a verified storage
  configuration, with the R640's PERC unqualified until checked. It also names `ftruncate` (no preallocation) and
  the buffered reads and restore. No start-time check and no diagnostic: we accept that.
- Still open as notes: `write_superblock` silently re-creates a wrong-size file at runtime, and the seed path has
  no ordering test.
- **Verdict at 482c9e10: APPROVE.**
