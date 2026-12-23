# Duet review: PR 617 (test_s1 driver_death waits for the chain's report)

- Head: `3ee35dd8965b4adf1ebc08381e9fb8fe4df1605f`. Test only. Rechecked just before writing.
- Codex: APPROVE at the same head (21:39 UTC, source review, no rerun).
- Verdict: **APPROVE** at `3ee35dd8`.

## Read

- `Engine::stage_slot`: `if (st == OK) st = wait_lsn(sh, c.lsn, ...)` comes before the `stage_chain ... status=` line, so a report with `status=OK` means STAGED is durable. A failed wait prints a non-OK status, and the test now asserts `["OK"]`, so a failure shows instead of hiding.
- `check_staged` still asserts `phase == 3`, `durable == 1`, `serving == 0`, count and digest. Nothing was weakened.

## Ran

- `test_s1.py driver_death` at this head: 3 of 3 pass (about 2.7 s each).
- Mutant: the `wait_lsn` before the report removed (the ordering the fix relies on): 3 of 3 still pass on this idle container.

## Note (nonblocking)

- N-1: no test pins "the chain reports OK only after STAGED is durable". If that ordering broke, this test would go back to flaking (the CI signature), not fail every time. We did not reproduce Fable's throttled-disk run.
