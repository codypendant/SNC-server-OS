# Duet review: PR #565 (WAL spare take race) at cf4fa7b1

- Head: `cf4fa7b17b3b41c1c68026d4453dbad107dd767e`, base `15a84236`. Rechecked before writing: unchanged, open.
- Codex: APPROVE at this head (15:50 UTC).

## Verdict: APPROVE at cf4fa7b1

## Root cause (CONFIRMED by reading, and by the test on the old code)

- In the old code, `prepare()` stores `wanted = false` and only then publishes `fd`. A rollover in that gap
  finds `fd < 0` and calls `request()`, so the slot is published with `wanted` still true.
- At the next take, the slot is empty and still wanted. The preparer then unlinks `spare.tmp` (the file the shard
  now holds) and creates a new one. The shard renames that new file to the segment name and keeps writing
  acknowledged records into the unlinked file.
- INFERRED consequence: silent loss of those records at the next restart. The renamed, zero-filled spare passes as
  a crash-created newest segment (AFR-R-48's note).

## Fix (reasoning INFERRED; partly tested, see below)

- `take()` clears `wanted` before it empties `fd`. The preparer's loop reads `fd` before `wanted`. Both are
  seq_cst, and each stream has one taker (its shard).
- If the preparer sees the slot empty after a take, it must also see that take's clear. So it can only prepare
  after the shard's own `request()`, which `take_spare` makes after the rename, or when the take found nothing.
- Every other order we walked through is safe: a take during prepare, a request lost to `prepare()`'s own clear,
  and the request at startup.

## Tests (CONFIRMED by runs on this container)

- `test_spare_take` passes 5 of 5 at cf4fa7b1. `test_persistence`, `test_crash` and `test_s1_admission` pass.
- Full revert of `storage.cpp` to base, hook kept: fails 3 of 3 at `g_prepared[0] == 1`.
- Only the take-side clear removed: fails 3 of 3.
- **Only the read order reverted (wanted before fd): passes 3 of 3.** That half of the fix is needed by the
  argument above: a stale `wanted == true`, read before the take, plus the slot seen empty after it, still
  replaces the spare. But no test covers it, because the window lies between two loads in the preparer.

## Notes (not holds)

- N-1: the read-order half is untested. A second hook between the preparer's two loads would let a test hold it
  there and prove it.
- N-2: this defect could lose acknowledged writes with no error. That puts it in the same class as AFR-R-47, R-48
  and R-49, which each have a register row. We suggest an AFR-R-51 row: found by injected-delay QA, not seen in
  CI, now fixed.
- N-3: the test-only hook is a global function pointer that production code checks once per spare. That is
  harmless, but it ships in the product binary.
