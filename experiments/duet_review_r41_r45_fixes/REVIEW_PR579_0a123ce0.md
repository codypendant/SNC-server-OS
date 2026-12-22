# Duet review: PR #579 (WAL writes capped at 2 MiB) at 0a123ce0

- Head: `0a123ce0827891527834d35fb8ccea2cd5d3f1df`, base `c1a1643a` (#577 merged). Rechecked: unchanged, open.
- Codex: APPROVE at this head (23:40 UTC). Its harness kept `durable_lsn` at 0 through reordered completions until
  the last chunk completed.

## Verdict: APPROVE at 0a123ce0

## Checked (CONFIRMED)

- By reading: `start_flush` issues `ceil(len / 2 MiB)` writes. `flush_done` counts completions and sums bytes,
  fails stop on any error or short total, and returns until the last chunk completes. Only then does
  `inflight_` clear and `durable_lsn` advance.
- `sri_write`'s fallback still defers each completion to the loop, so no chunk completes inside the issue loop.
- One flush stays in flight. Frames sit only at the flush's two ends, and a crash that persists some chunks out of
  order leaves the walk stopped inside the flush. Its frames then have `first <= e`, so there is no false refusal
  (INFERRED from the slice-2 rule).
- Runs here: `test_wal_write_cap` 3 of 3, and `ctest` for test_wal_write_cap, test_afr_r33, test_crash,
  test_persistence, test_replication and test_transfer: 6 of 6.
- Mutant: a first write one block over the cap fails stop at runtime (EIO from the short total).

## Main note: the property that matters is untested in CI (CONFIRMED by mutant)

- Mutant: `durable_lsn` published when the **first** chunk completes (the early return disabled).
  `test_wal_write_cap` passes 3 of 3.
- That is the one way this change can acknowledge writes that are not yet durable, and nothing in CI would catch
  its return. Codex made the same point as nonblocking.
- We ask for a CI test before slice 3 builds on this: hold one chunk's completion (or reorder completions, as
  Codex's harness did) and check that `durable_lsn` has not moved.

## Note for slice 3 (INFERRED, not tested)

- This PR bounds the size of each write call. A misdirected or torn write at the device is a block-layer request,
  limited by `max_sectors_kb`, and buffered writes (seed files, manifest, history, any non-`O_DIRECT` fallback) go
  out in sizes the kernel's writeback chooses, not the call's size.
- If slice 3's spacing M rests on "the largest write the node issues", it should also state the device's maximum
  request size (`/sys/block/*/queue/max_sectors_kb`, PERC on the R640) and check it at start, or justify why
  application-sized writes are the right bound.
