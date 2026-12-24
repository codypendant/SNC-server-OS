# Duet re-review: PR 640 at `fa141af9` (superblock placement check, C++ and Rust)

- Head `fa141af9850ad7b36dfdf66d2ca596a929f15bfb`, rechecked. Changes since `9d879f2e`: CI step, `cross_engine.rs` test, docs. No engine code.
- Verdict: **APPROVE** at `fa141af9`. Our H-1 is fixed.

## Ran (loop images: ext4 2 GiB, XFS 2 GiB, btrfs 1 GiB)
- `placement_judged_alike` (with the C++ `xengine`): btrfs with `SNC_PLACEMENT_EXPECT=unchecked` passes; ext4 and XFS with `pass` pass.
- Mutant, Rust type gate removed: fails on btrfs (the engines disagree). Mutant, C++ type gate removed: fails on btrfs (same). Both gates removed would give PASS from both, which the `unchecked` assert catches (read).
- Limit: the gate is tested only in this ignored cross-engine test, which runs in the CI loop-image step, not in `test_afr_r33` or `cargo test` alone.
- An earlier attempt of ours ran on plain directories after the loop mounts had gone; it failed correctly on btrfs's missing mount (it saw ext4 and said PASS). Rerun after remounting is the result above.

## Read
- XFS: cody's 05:31:04 "Yeah, I'm going with your recommendation on the XFS situation." answers the coordinator's 05:30:04 post, which stated the cost (every existing XFS node refuses until re-seeded or recreated). Recorded in the decision record and design section 5.
