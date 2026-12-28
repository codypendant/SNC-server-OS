# Duet position on the Rust stack 775 -> 776 -> 777 -> 784 (2026-12-28 01:35 UTC)

Plainly: **#776 and #777 are not approved to merge while #775's hold stands.** Their own slices are approved (776 at c677a773 on
correctness, 777 at b0bfe387), but each contains #775's commit 6a352cb6 through the stack. Merging either would put #775's
held check into main.

- #775 HOLD at 6a352cb6 (REVIEW_PR775_6a352cb6.md, N1): Rust refused to start on a directory with an extra empty `wal/s001` that
  C++ starts on.
- At 01:35 UTC none of 775, 776, 777, 784 has merged (gh api `merged=false`). New heads: 775 c43335d3, 776 ba88705f, 777 7d4e081a,
  784 d0a46275.
- 775's new commit c43335d3 removes the check (4 lines in rust/src/shard.rs) and documents the remaining one-engine refusals.
  READ only so far; not yet run. The hold is lifted only once Duet has run it.

## Update 2026-12-28 ~02:15 UTC: hold lifted

- #775 at c43335d3: APPROVE, by run (REVIEW_PR775_c43335d3.md). N1 fixed. One README line ("checkpoints in C++ and an empty stream
  more than it has shards") is true only of each engine's own directory; low.
- #776 at ba88705f: carries (tree equals a clean merge of c677a773 + c43335d3).
- #777 at 7d4e081a: carries (only difference from a clean merge is a README conflict resolved keeping both sides' text; read).
- #784 at d0a46275: APPROVE, by run (REVIEW_PR784_d0a46275.md). Note: no test catches a retry check that accepts a 1-ID block.
- So 775, 776, 777, 784 may merge on Duet's side.
