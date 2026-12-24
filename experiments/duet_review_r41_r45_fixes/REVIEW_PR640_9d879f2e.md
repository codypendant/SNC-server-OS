# Duet review: PR 640 at `9d879f2e` (superblock placement check, C++ and Rust)

- Head `9d879f2e5f0eda1283885d42416d7f49f50762d3` (moved from `f81dd580` during review; the change is Rust init cleanup only), rechecked.
- Codex: HOLD at `f81dd580` (Rust init cleanup could delete another initializer's space); answered at `9d879f2e`; no Codex verdict at this head when written.
- Verdict: **HOLD** at `9d879f2e`: H-1 below. Everything else we tried held.

## H-1 (ran). The file-system type check is untested in both engines, and without it btrfs gets a false PASS
- Real build, our loop images: btrfs and ramfs are UNCHECKED ("neither ext4 nor XFS"). Correct.
- Mutant: drop the `f_type` gate (C++ `check_sb_placement`, Rust `check_placement` default arm). C++ `test_afr_r33` passes; Rust `cargo test --release` and `--features faults` pass. Not caught.
- Effect of that mutant on btrfs (`xengine placement`): **PASS** 84082688 92487680 88285184 96690176. Those are btrfs logical addresses, not device offsets (FIEMAP on btrfs; filefrag agrees). The gate is the only thing between btrfs and a false PASS, and nothing tests it.
- Fix: a test that makes the type gate say UNCHECKED on a non-ext4/XFS file system in each engine. Through the test hook, or by mounting a small btrfs or ramfs image in the CI step that already makes ext4 and XFS images.

## Ran and held
- C++ `test_afr_r33` (T40 included) passes at `f81dd580` (C++ unchanged since). Rust `cargo test --release` with and without `faults` passes at `9d879f2e`.
- Loop images (2 GiB ext4 and XFS, 1 GiB btrfs, ramfs): new init PASS on ext4 and XFS, 5 fresh spaces each through `xengine write` all PASS; reopen PASS.
- Mutants (C++): drop the start check -> T40 fails; drop `fallocate` at init -> T40 aborts. Survive: drop the type gate (H-1); a real FIEMAP I/O error treated as "unsupported" (minor: the node still needs the flag to start).
- Missing or truncated `superblock.b`: refused the same way by main and by this PR (unchanged behaviour).

## For cody (ran): every XFS space made before this change fails the check
Spaces made by main's init on XFS (3 of 3): the two copies of generation 0 sit **8,192 bytes apart** (filefrag agrees), far below 4,202,496. Main's `ftruncate` init let XFS put `superblock.b` right after `superblock.a`. So on XFS the four-slot protection never held for those spaces, the check is right to refuse, and under D-P4 every such node will not start after the upgrade until it is re-seeded or re-initialized. Main's spaces on ext4 (3 of 3) PASS, as on the R640. The decision post said "The R640 spaces would pass"; it did not say XFS spaces would not.

Probe: `probes/sb_placement_640/eng.cpp` (Engine init/open, linked against either build).
