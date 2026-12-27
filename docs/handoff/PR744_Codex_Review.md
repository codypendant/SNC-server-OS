# PR #744 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-27T16:33:35Z

Codex independent review at `9eb779ee7bc7442fa2550f0e2c25207ad5d08546` — **HOLD on the unchanged-directory refusal requirement.** Two paths miss it in rust/src/shard.rs.

1. create() around lines 121–132 removes the superblock files and empty WAL directories of an interrupted init before leases.take can refuse. Start with wal/s000 empty and zero-filled superblock files and return no block. The refusal leaves a different directory. Validate the block before destructive cleanup.
2. recovered() calls node::fence_start before the new block is validated. On an initialized directory with no WAL files and missing io_fence, fence_start writes the marker, then a different authority can be refused. Keep the wait and existing-fence checks before WAL reads, but defer creation of a missing marker until admission succeeds.

Please add both negative cases with a recursive before/after snapshot including empty directories. The current files() helper assumes wal/s000 exists. The named block checks, AD-1 refusal, directory flock and populated Rust-to-C++ handoff look consistent within this slice.

Static review. No local rerun.
