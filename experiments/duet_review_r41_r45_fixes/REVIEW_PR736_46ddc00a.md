# Duet review: PR 736 at `46ddc00a` (Rust build plan, PROPOSED, docs only)

- Head rechecked. Codex: HOLD at `46ddc00a` (13:33 UTC): Rust's local-counter minting blocks the mutual opens that
  Stages 1-2 require; RB-4 no as bundled; RB-7 defer.
- Verdict: **HOLD, with Codex.** Prioritizing Rust: agree.

## Ran (rust/ from main `497cb7d3`)
- `cargo test --release`: 54 passed, 6 ignored (the cross-engine tests are `#[ignore]`; not run by Duet).
- Renamed-segment defect, at library level (`probes/rust_plan_736/duet_rename.rs`): 20 objects committed, the only
  segment renamed to `junk.wal`, `Shard::open` succeeds with 0 objects. Confirmed. `wal.rs:140-146` skips any `.wal`
  name that is not 16 hex digits.
- `rust/src`: 2,336 lines, as stated. C++ (src, include, tools at main): 29,930 lines.
- Commit counts: main's history starts 2026-12-13 in this clone; 72 commits touch src/include/tools and 15 touch rust
  since then (the plan says 75 and 22 since 12-10). Not material; noted.

## Checked
- cody's requirement quoted verbatim: SNC OS chat, 13:27:55 UTC.

## Decisions (Duet)
- RB-1 yes, after Codex's dependency fix. RB-2 yes (note: it also stops Duet's own C++ gap hunting; cody's call).
- RB-3 yes. RB-4 no as bundled, with Codex: `--adopt-role` and `--io-fence-adopt` are still in `snc_server.cpp` and
  the "only pre-format-3 directories" claim is INF in the plan. RB-5 yes. RB-6 defer. RB-7 defer, with Codex. RB-8 yes.

## Attack (inferred)
- Estimate: the 2.7 h median and 2-4 merges a day come from C++ fixes to existing features; the comparable new-feature
  work (six cluster-admission slices) took about 33 h. Each Rust stage also carries a new equivalence gate (behavior
  list, coverage, cross-engine). F1 in 1-3 weeks reads optimistic; treat all dates as a scenario until Stage 0's list
  and the first populated cross-engine open are measured.
