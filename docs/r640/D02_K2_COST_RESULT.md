# R640 D02-K2-COST: result (AFR-D-02 D02-3, gate 3)

**Verdict: FAIL.** Both depths fail both limits. Under D02-3, the K2 watermark is **not admitted as built**. The
single-copy residual (U-a/U-b, newest flush) stays **UNRESOLVED**.

The criteria come from the card (`docs/r640/D02_K2_COST.md` at `1f2252fd`). They were fixed before the run and are
applied here unchanged. cody gave the go for the run on 2026-12-24.

Labels: FACT-RUN (read from the evidence files), INF (inferred, not measured).

## Run

| Item | Value |
|---|---|
| Evidence | branch `r640-d02-k2-cost`, commit `a5c95fb7` (its parent is `1f2252fd`, the K2 head), `bench/results/r640-d02-k2-cost/` |
| Arms | MAIN `4fb3dd06` (the base the K2 branch starts from); K2 `1f2252fd` (draft PR #612, never merged) |
| Kernel | 6.8.0-155-generic |
| Host | 72 CPUs `performance`, `numa_balancing 0` (`d02-k2-cost.host.txt`) |
| Idle baseline | 10 s blktrace on the data SSD: 22 I/Os queued, 2 flush/FUA, both from `jbd2/sda1-8` (`d02-k2-cost.idle.txt`) |
| Pushed | 2026-12-24 02:32 UTC |

SHA-256 of the evidence files other than the 56 per-run logs, as pushed:

```
aee1853097e891b705e72ef0a9ca016ab3ab1078898be58b696a0680fc08be23  d02-k2-cost.run.log
e62fdf24ff81a8fc68537c89d2fb6ce8a88d5d5fa1fc2446aa33bdc1261dae75  k2_cost.json
f9da1f3a7512aafcb23f43ee3e1cd9ea55bc9f291ec6f464e596cf7a2cf4d828  d02-k2-cost.host.txt
ba2ae3bc4cdfa900f7b515d7dfa4704a76eb4af0b7bdf46ef9710821b965071d  d02-k2-cost.idle.txt
0364dba9ec8929732cf12687f815a5bcd3446a98d7df5132be4947450ada9d9a  d02-k2-cost.sudo.txt
023b018317b715e3259f7e1a377327d967439585d71412bdb1a90aafd05adb4e  kernel.txt
86ff23fda84132d3400c2b03afad11dbdb4f05579134a72039f5401658d5acab  lscpu.txt
```

## Gate [FACT-RUN]

The numbers are medians of 7 reps, recomputed here from the 28 `"rep"` lines in `d02-k2-cost.run.log`. They match
the runner's `VERDICT` line.

| Depth | MAIN ops/s | K2 ops/s | Ratio (≥ 0.90) | MAIN p99 | K2 p99 | Ratio (≤ 1.10) | Result |
|---|---|---|---|---|---|---|---|
| 1 | 4,134 | 3,542 | **0.857** | 286.7 µs | 319.5 µs | **1.114** | FAIL |
| 12 | 37,374 | 30,939 | **0.828** | 507.9 µs | 589.8 µs | **1.161** | FAIL |

## Validity [FACT-RUN]

The card's INCOMPLETE conditions do not apply:
- Every arm has 7 reps at each depth.
- Every K2 run has `watermark: true`, and every MAIN run has `watermark: false`.
- No run erred or timed out, and the runner reported no `INCOMPLETE` line.
- All 56 per-run logs, one bench and one server log for each of the 28 runs, are on the branch.

The reps are tightly spread:
- **Depth 1:** MAIN ran 4,118 to 4,142 ops/s and K2 ran 3,496 to 3,547. Every p99 falls in a single histogram
  bucket per arm (286,720 and 319,488 ns).
- **Depth 12:** MAIN ran 33,950 to 37,482 and K2 ran 30,373 to 31,094.
- **Two MAIN outliers at depth 12:** rep 0 had the lowest throughput (33,950 ops/s) and another rep had the highest
  p99 (737 µs). The medians do not depend on them: dropping either leaves both ratios outside the limits.

## Reading [INF]

- **The cost:** one extra synced 4 KiB watermark write per WAL flush costs about 14% to 17% throughput and adds 11% to
  16% to p99 on this SSD. That is less than the exploratory dev-VM dry run (0.79x and 0.66x), but still beyond the
  10% limit at both depths.
- **What the result settles:** gate 3 was the precondition for putting K2's format and upgrade question to cody.
  Since it failed, no format decision follows from this run.
- **Gate 2 still stands:** the evidence on #612 (Codex and Duet APPROVE at `3a15ed88`) remains valid as a record of
  what K2 detects. #612 and its branch stay as they are: an unmerged draft.

## Open, for cody (none started)

- **D02-2 (PY).** This is the direction recorded in `docs/AFR_D02_END_OF_LOG_DESIGN.md`.
- **A cheaper single-copy candidate.** This would be a different mechanism with its own gates 1 to 3.
- **File-system research.** This covers the ZFS, btrfs and dm-integrity evaluation in PR #628 (open, PROPOSED).

No further K2 engineering happens unless cody asks for it.
