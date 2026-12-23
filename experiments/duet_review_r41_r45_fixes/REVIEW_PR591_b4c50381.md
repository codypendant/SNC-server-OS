# Duet review: PR 591 (failed server starts stop what they started)

- Head: `b4c50381c4a96d8bb558563ce98391381258b1ef`, base `b9a685b7`. Head rechecked just before writing.
- Verdict: **APPROVE** at `b4c50381`.
- Codex: APPROVE at the same head (2026-12-23 11:24 UTC), with a nonblocking note Fable accepted for later.

## Runs (CONFIRMED, this machine, binaries built from #592's tree)

- `test_net_bench_rate.py` in full: all scenarios pass, `own` included. No server or witness left after.
- `test_resp_bench.py orphan flags` (the stand-in needs no Garnet): both pass, nothing left after.

## Mutants (CONFIRMED)

| Mutant | Result |
|---|---|
| `Server.__init__` re-raises without `close()` | `own` fails: "its witness still runs" |
| `Garnet.__init__` re-raises without `close()` | `orphan` fails: "the server still runs" |

## Note (nonblocking)

- N-1: on that regression, `own` leaves the witness running after the test exits (we saw it and stopped it). This is the same gap Codex noted for `orphan`; the fix Fable plans for `orphan` should cover `own` too.
