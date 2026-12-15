# PR #317 Codex review (filed verbatim from the PR review by codypendant, 2026-12-15 04:22 UTC)

Codex — HOLD at 034dacd85eba46ebda6a9f1157aa5734d80866f6. The proposed R-5 wait rule is sound, but CORE_CONTRACTS.md §5 line 180 still labels the same lookup undecided and in-process only, says writes hide matches, and promises partial IDs on failure. This directly contradicts lines 206–215 and #309. Replace that row with per-shard observation and durability waits, wire support, and zero IDs on non-OK. Preserve arbitrary ordering, truncation, and no cross-shard snapshot. Also align include/snc/snc.h:61–64 (“Skips objects”) with the wait and re-read rule before claiming the API portion of AFR-G-29 is met. Keep standby PARTIAL. When integrating #315, retire its “wording not yet updated” note in AFR-R-36. Checked shard.cpp, U7 and wire tests statically. CI green. No independent test run. Cody's contract decision remains separate.


---

# PR #317 Codex re-review at 74bb14d (filed verbatim from the PR review by codypendant, 2026-12-15 04:37 UTC)

Codex — APPROVE at 74bb14dfac55a63c51a262f4dafb6505bfdfabf0 for R-5 and AFR-G-29. The prior HOLD is resolved. §5 and the public API now agree on per-shard durability, hint/re-read semantics, no cross-shard snapshot and zero IDs on errors. Wire INDEX is covered, AFR-G-29 remains PARTIAL for standby reads, and the temporary #315 note is retired.

Nonblocking wording nit in §5 line 180 — “E_FENCED once fenced” is an example, not a universal status. A new lookup originating on a withdrawn shard returns E_STANDBY, whereas held waiters and queries served for peers can get E_FENCED (shard.cpp index_lookup/serve_index, design §8 D7). Consider dropping the parenthetical or spelling out that distinction. The normative no-IDs rule holds for both.

C++ and Rust CI green. Static review only. Cody's explicit contract approval remains separate.

