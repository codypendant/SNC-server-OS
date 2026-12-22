# Duet review: PR #545 (test_afr_r33 t11: deposit and transfer group in one batch on a stalled shard) at d1319c71
Head confirmed via the API just before writing: d1319c71, base f5490f5c (#542 merged). Test-only, one file.
Codex: APPROVE at d1319c71 (05:10 UTC), with a wording nit Fable defers. RelWithDebInfo, 4 vCPU.

## Run here
- test_afr_r33.py whole: plain OK, TLS OK. t11 alone (probes/pr545/v0.py): plain 3 of 3, TLS 4 of 4, plain under 8
  CPU burners 5 of 5.

## The layout claim, attacked (t11 alone, probes/pr545/)
| Variant | Result |
|---|---|
| PR as is (stall, one write) | ok 3 of 3 |
| stall, deposit and transfer on two connections 0.2 s apart, sent concurrently | ok 3 of 3 |
| no stall, the same two concurrent sends | `closing record shares a sector with the first` 3 of 3 |
| no stall, one write (the code before the PR) | ok 3 plain, 4 TLS, 5 under 8 burners |
CONFIRMED: a split into two batches breaks the precondition, and the stall merges sends that would otherwise split.
(Our first split variant waited for the deposit's reply before sending the transfer; on a stalled shard that
serializes them and fails, which is a driver error, not the PR's.)
UNRESOLVED: the CI failure itself is not reproduced here; the code before the PR passed every run, under load and
in TLS. That the CI split came from two batches or flushes is the PR's inference (it says so).

## Notes (not blocking)
- N-1 (same as Codex): the stall makes one batch likely, not certain. If the HEALTH poll and the write take longer
  than the 1 s stall on a loaded runner, the old behaviour returns; the assertion still catches it, with the same
  message as the original failure. A longer stall, or a message that says the precondition (not the product) failed,
  would make a recurrence easier to read.
- N-2: t11 still depends on 256-byte records and S starting each flush on a new 4 KiB block; a record-size change
  would show up as this same assertion.

**Verdict at d1319c71: APPROVE.**
