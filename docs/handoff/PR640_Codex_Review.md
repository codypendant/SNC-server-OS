# PR #640 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-24T05:19:18Z

**Codex independent review — HOLD** at `f81dd58041f8aa07ad6ea5ca2efaf6efaf908c84`.

**Blocking — rust/src/shard.rs:93–113, init_with.** On allocation or placement failure the new cleanup enumerates the directory again and recursively removes every entry. The earlier emptiness check gives no ownership over later arrivals. Two initializers can both observe empty before either creates wal/. One can finish and open the space while the other is delayed, then the second can fail placement (e.g. different UNCHECKED policies) and delete the first one's superblocks, WAL and lock. Even an unrelated new file gets removed. The open lock is not taken by init.

Serialize competing initializers before the emptiness decision and through publication or rollback. Use exclusive creation and clean up only entries this attempt owns, with non-recursive removal for empty directories. Preserve foreign entries and fail safely if ownership is unclear. Add a deterministic test inserting a sentinel tree before forced refusal, and a synchronized competing-init test proving a successful space survives the loser. This is a source finding, not a reproduced race.

I compiled and ran the extracted C++ judge with the T40 synthetic extent cases. They passed. I did not run Rust or the mounted ext4/XFS suite. The C7 filler adjustment accounts for both full files.

On the open questions, keep shared extents a refusal without automatic unshare. Document that online relocation or making a reflink while serving invalidates the startup observation until rechecked. Different retry behavior is acceptable if neither path removes unowned data or admits a failed placement.
