# Duet review: PR #570 (test_spare_take follow-up to #565) at 0ce4f7ea

- Head: `0ce4f7ea220f3d03043842254d490cb5a53f2924`, base `7e47f314` (#565 merged). Rechecked: unchanged, open.
- Codex: APPROVE at this head (18:14 UTC).
- CI when checked: the Rust, durability and role jobs had passed. Fast tests and TLS tests were still running.

## Verdict: APPROVE at 0ce4f7ea

This closes our #565 note N-1: the preparer's read order is now tested.

## Product change (CONFIRMED by reading)

- `run()` reads `fd`, calls a test-only hook, then reads `wanted`. This is the same seq_cst order as #565,
  and the `wanted` read is still short-circuited. Only a nullptr check is added, on the preparer thread.

## Runs (CONFIRMED, 4-CPU container)

- 10 of 10 alone, and 20 of 20 run at once with 3 busy-loop burners.
- Read order reverted around the hook (`wanted`, then hook, then `fd`): fails 3 of 3 at line 146, the new case.
- Take-side clear removed: fails 3 of 3 at line 113, the first case.
- Ours: `prepare()` no longer clears `wanted`. Fails 3 of 3, but at line 136, the new case's setup (the
  preparer never wakes to be held), not at the property check. It is still caught.

## Notes (not holds)

- The new case relies on `g_release` staying true from the first case. A reordered `main()` would block in
  `on_prepared` until the 10 s bound. Resetting `g_held` and `g_release` at the start of each case would remove
  that coupling.
- Our N-3 (test hooks ship in the product binary) now applies to two hooks. Both are on the preparer thread only.
- N-2 (an AFR-R-51 register row) is moved to the queue thread, as the PR says.
