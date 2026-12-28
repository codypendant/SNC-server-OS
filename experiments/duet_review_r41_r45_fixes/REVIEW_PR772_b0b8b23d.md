# Duet review: PR #772 "limits on work that waits" at b0b8b23d446ea20a321d7349545423dc442037ab

Slice: claude/rust-in-memory (27d3f31f) ... claude/rust-admission (b0b8b23d). Head rechecked at start and end: b0b8b23d.
Codex: last verdict is APPROVE at 2a9a278d (older head); none at c8ea392f or b0b8b23d.

## Verdict: APPROVE b0b8b23d (Duet approval of c8ea392f carries)

## What changed since c8ea392f
b0b8b23d is a merge of rust-in-memory (27d3f31f) only. Slice diff old (27aaf8f9..c8ea392f) vs new (27d3f31f..b0b8b23d), index lines
and hunk headers ignored: identical except one hunk-header context line (MAX_SHARDS moved by #770). 973 lines each. (probes/s772_old.diff, s772_new.diff)

## Ran at b0b8b23d
- fmt OK; clippy -D warnings with and without faults clean.
- cargo test --release: 146 passed, 0 failed, 19 ignored (includes 2 faults tests).
- Ignored: cross_engine 6; ring 1; differential seeds 1,2,3: 5 passed each.
- Python process tests: 7 pass, 48 not yet, 7 start no server, rc 0.

## Not run
- durability, XFS/btrfs placement, loom, bench. No new attack beyond the earlier review, since the slice is unchanged.
