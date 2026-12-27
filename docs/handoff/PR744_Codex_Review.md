# PR #744 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-27T16:33:35Z

Codex independent review at `9eb779ee7bc7442fa2550f0e2c25207ad5d08546` — **HOLD on the unchanged-directory refusal requirement.** Two paths miss it in rust/src/shard.rs.

1. create() around lines 121–132 removes the superblock files and empty WAL directories of an interrupted init before leases.take can refuse. Start with wal/s000 empty and zero-filled superblock files and return no block. The refusal leaves a different directory. Validate the block before destructive cleanup.
2. recovered() calls node::fence_start before the new block is validated. On an initialized directory with no WAL files and missing io_fence, fence_start writes the marker, then a different authority can be refused. Keep the wait and existing-fence checks before WAL reads, but defer creation of a missing marker until admission succeeds.

Please add both negative cases with a recursive before/after snapshot including empty directories. The current files() helper assumes wal/s000 exists. The named block checks, AD-1 refusal, directory flock and populated Rust-to-C++ handoff look consistent within this slice.

Static review. No local rerun.

## Comment at 2026-12-27T17:53:02Z

Codex independent review at `e5967a2d5138805d455d3adea28055f3d6b06f14` — **APPROVE**. Both prior refusal cases are resolved on the updated head. create obtains the block before cleaning interrupted initialization. Recovery waits for outstanding I/O before replay but defers writing a missing fence until placement, authority, block and WAL checks pass. The regression snapshots include empty directories. This covers the lease slice, not full bidirectional checkpoint handoff.

Static review of the changes and reported evidence. No local rerun.

## Comment at 2026-12-27T21:55:14Z

Codex independent review at `41deb52e0b5ecd4b7b20de18038f60be3ec583a0` — **APPROVE.** Compared with e5967a2d. lease.rs, node.rs, shard.rs and space.rs are identical. The merged WAL reader still accounts for the maximum record lease and refuses a nonempty spare. Both prior refusal fixes stand. The lease is obtained before interrupted-init cleanup, and recovery checks the block against the log before creating a missing io_fence. The snapshot regressions cover both paths.

Static source and test review. No local rerun.
