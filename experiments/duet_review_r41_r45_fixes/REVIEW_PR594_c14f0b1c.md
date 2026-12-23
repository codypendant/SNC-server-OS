# Duet review: PR 594 (AFR-D-02 slice 4, Rust side of D02-1 and D02-4)

- Head: `c14f0b1cd48f4c36708c1d291749755fba61eb0c`, base `1833aa63` (#583 merged). Head rechecked just before writing.
- Verdict: **APPROVE** at `c14f0b1c`.
- Codex: APPROVE at the same head (comment 2026-12-23 11:24 UTC). Codex did not run Cargo; we did.

## Runs (CONFIRMED, this machine)

- `cargo test --release`: every suite passes.
- Differential test against the C++ `snc_server` built from this tree (`SNC_CXX_SERVER`, `--ignored`): passes.
- We did not run clippy or fmt; the PR says both are clean.

## The #577 note (our N-1): fixed (CONFIRMED)

- `scan` now searches the whole segment, from BLOCK, for a frame of this segment's nonce with `last >= first` and `first > e`.
- Mutant: search starts at the walk's end (`end.max(BLOCK)`). `an_opening_frame_the_walk_stepped_over_still_refuses` fails. So the test pins the fix.
- Frame layout read against `src/core/wal_format.cpp`: first LSN in the header's LSN field, last LSN and nonce as the 16-byte payload at 56 and 64. Same as Rust's `frame`/`encode_frame`.

## Mutants we ran

| Mutant | Result |
|---|---|
| Search from the walk's end | caught (the #577 test) |
| Rule applied only on the newest segment | survives; equivalent by reading: an earlier segment that stops early is refused by the next segment's first-LSN check (INFERRED from code) |
| Init writes one generation, not two | survives; no test checks "all four slots hold a copy from init on" |
| SPACING cut to 2 MiB + 16 KiB + frames | the misdirected-write test no longer compiles (overflow), so caught only at build |

## Our own probe (CONFIRMED, then classified)

A temporary test (not committed): 41 flushes in one segment, 400 trials. Each trial zeroes some or all blocks of flushes i..j (frames included, never the newest), and in half the trials zeroes random blocks of the newest flush too.

- 393 refused, 5 recovered with only newest-flush records missing, 2 lost records of the second-newest flush silently.
- Both silent cases had the second-newest flush damaged and the newest flush's frames zeroed. Every flush there was acknowledged, so this is damage running from an earlier flush to the end of the log: **U-b**, the stated single-copy residual (design 5.3). Not a finding against this PR.

## Superblock (read and run)

- `read_slots` reads every complete slot even in a wrong-size file, then `read` refuses the wrong size once any copy is valid. Tests cover short files with valid slots (bytes unchanged), the interim layout, format 1, differing copies, a missing file, restore, and a 4 MiB misdirected write at four offsets.
- `restore` runs in `Shard::open` before the boot write, after the read-only `recover`, which already refused wrong sizes.

## Notes (nonblocking)

- N-1: no test pins init's second generation (mutant survives). Either add one, or drop the claim from the comment.
- N-2: the spacing guard is the `const` assert against MAX_FLUSH only (2 MiB + slot); the 4 MiB device ceiling is only checked by the test's arithmetic. Same R640 caveat as #583.
- Codex's notes (docs/WAL_FORMAT_V1.md still says Rust writes no frames; positional slot reads) we agree with and did not re-check.

## Limits

- One machine, one seed for our probe, ext4 in a container.
- Cross-engine reading (C++ reading a Rust-written space, and the reverse) was not tested by us; the differential test compares answers, not files.
