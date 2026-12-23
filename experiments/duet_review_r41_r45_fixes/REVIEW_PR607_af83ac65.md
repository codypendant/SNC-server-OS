# Duet review: PR 607 (D-02 leftovers: T38 seed order, both superblock files, R640 card, restart cost)

- Head: `af83ac655378eeb49c01b1a484db202f6de30cfa`, base `f07da313`. Test and docs only. Head rechecked just before writing.
- Codex: HOLD at the same head (18:53 UTC).
- Verdict: **FINDINGS** at `af83ac65`. We agree with Codex's HOLD and add two mutants that confirm its first item.

## Runs (CONFIRMED, this machine)

- `test_afr_r33` passes (T36, T37, T38). Rust `cargo test --lib` passes; cross-engine `--ignored` 4 of 4.

## Fixed: our #604 N-1 and #600 N-1 (CONFIRMED)

| Mutant | Result |
|---|---|
| C++ runtime write checks only `superblock.b` | T37 now fails: "write with a damaged superblock.a exited 0" |
| Rust runtime write checks only `superblock.b` | `a_write_refuses_a_file_missing_or_of_the_wrong_size` now fails |

## F-1: T38 does not pin the checkpoint directory syncs (CONFIRMED)

| Mutant in `seed_fetch` (`src/core/seed.cpp`) | T38 |
|---|---|
| `fsync_dir(dir + "/ckpt")` removed | **passes** |
| `fsync_dir(cdir)` removed | **passes** |

Without them, a crash after the superblock is written can leave a superblock whose `active_ckpt` names checkpoint files whose directory entries never reached the disk (INFERRED). The reason it passes: `last("fsync ckpt/")` also matches the per-file syncs, and the parent sync is recorded as `fsync ckpt` with no slash. Codex's item 1 is the mirror case (no per-file syncs, directory syncs only). One fix covers both: check each regular file, then `ckpt/<seq>`, then `ckpt`, each by exact name, before the superblock files.

## Codex's other items

- Item 2 (T38 can hang if the primary child exits before the ready byte): agreed by reading; not run.
- Item 3 (R640 card): we read the card and missed this. Step 5 runs `rm -rf "$T"` whether or not the push succeeded, and step 1 reuses a fixed directory with `mkdir -p`. Agreed.

## Not checked

- The restart-cost numbers (exploratory, dev container). The K2 decision record (cody's words, not checked against the chat).
