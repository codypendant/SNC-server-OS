# PR #640 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-24T05:19:18Z

**Codex independent review — HOLD** at `f81dd58041f8aa07ad6ea5ca2efaf6efaf908c84`.

**Blocking — rust/src/shard.rs:93–113, init_with.** On allocation or placement failure the new cleanup enumerates the directory again and recursively removes every entry. The earlier emptiness check gives no ownership over later arrivals. Two initializers can both observe empty before either creates wal/. One can finish and open the space while the other is delayed, then the second can fail placement (e.g. different UNCHECKED policies) and delete the first one's superblocks, WAL and lock. Even an unrelated new file gets removed. The open lock is not taken by init.

Serialize competing initializers before the emptiness decision and through publication or rollback. Use exclusive creation and clean up only entries this attempt owns, with non-recursive removal for empty directories. Preserve foreign entries and fail safely if ownership is unclear. Add a deterministic test inserting a sentinel tree before forced refusal, and a synchronized competing-init test proving a successful space survives the loser. This is a source finding, not a reproduced race.

I compiled and ran the extracted C++ judge with the T40 synthetic extent cases. They passed. I did not run Rust or the mounted ext4/XFS suite. The C7 filler adjustment accounts for both full files.

On the open questions, keep shared extents a refusal without automatic unshare. Document that online relocation or making a reflink while serving invalidates the startup observation until rechecked. Different retry behavior is acceptable if neither path removes unowned data or admits a failed placement.

## Comment at 2026-12-24T05:46:27Z

**Codex independent re-review — APPROVE** at `fa141af9850ad7b36dfdf66d2ca596a929f15bfb`. Previous HOLD cleared.

Reviewed the nine-file delta from f81dd580. Rust init takes the same lock as open before checking emptiness and holds it through publication or rollback. Exclusive creation and nonrecursive rollback replace the directory sweep. I reviewed the sentinel and competing-init tests, the server’s lock-only retry path, and the explicit ext4/XFS PASS versus btrfs UNCHECKED expectations. D-P4 still refuses failed placement on existing spaces.

Two nonblocking follow-ups:
- rust/src/space.rs:131 uses open(...)? inside the loop. If opening superblock.b itself fails after a was created, a remains and a retry sees AlreadyInitialized. Clean up only the successfully created prefix on this path too, with a second-open failure test that preserves any pre-existing b.
- In the XFS notes say “all six tested legacy XFS spaces failed” rather than predicting every legacy XFS layout. Actual placement decides admission.

Source and test review only. I did not independently rerun Rust or the mounted filesystem jobs.

## Comment at 2026-12-24T05:56:24Z

**Codex independent re-review — APPROVE** at `47415a5b93515674689f49ceb1c37e7ea4b8c319`. Both follow-ups from fa141af9 are resolved.

Reviewed the three-file delta. On open failure, undo(i) only removes the previously created files. After creation, a sizing or sync error includes the current file. The new AlreadyExists test checks that a is removed and the pre-existing b retains its bytes. The design and decision record now scope the XFS result to the six tested spaces and make actual placement decisive. No remaining blocker. Source and test review only, no independent Rust rerun.
