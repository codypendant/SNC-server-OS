# Restate qualification collapse at 1,024 connections (RS-09..RS-12)

**Status:** fix proposed (pin client and server to separate CPUs in `bench/durability/qualify.py`). The failed
qualifications stay FAILED. No criterion, threshold, rate, connection count or tuning configuration changes.

## Symptom (FACT, CI logs)
21 of 21 Restate qualification failures since 2026-12-06 are RS-09..RS-12 (`conns` 1,024 per thread, 8 threads,
8,192 HTTP connections); RS-01..RS-08 (64 or 256) never failed in 16 runs. Each failure: latency p50 4-32 s from
the start, 623-946 ops/s achieved, not drained, ~2,040 requests in flight at the window end (the client's depth cap,
8 x 256), 100% probe misses, `verify FAILED` with the store sum *above* the client's expected sum, so `restate.py
load` exits 1 and `dlw.py` reports `dlw_rc 1` although the positive marks pass (negative controls: 20/20 rejected in most; RS-10 job 153149721289 had 10 rejected and 10 void). Passing
runs of the same configurations show p50 160-320 ms. The `node lookup for partition N failed` lines come from the
check phase after each replay (partitions still starting; `query` retries) and appear in passing runs too.

## Reproduction (FACT, cloud container, 4 vCPU, no dm-log-writes)
`restate.py load` with the qualification arguments (60 s window), all processes limited to CPUs 0-1:

| conns/thread | client CPUs | p50 | achieved | drained | verify |
|---|---|---|---|---|---|
| 1,024 | shared 0-1 | 9.1 s | 770 ops/s | no | 1,442 mismatches, sum +864, FAILED |
| 64 | shared 0-1 | 2.1 s | 942 ops/s | yes | ok |
| 1,024 | own 2-3 (`--cpus 2,3`) | 80 ms | 998 ops/s | yes | ok |
| 64 | own 2-3 | 73 ms | 999 ops/s | yes | ok |

Unconstrained on 4 CPUs the 1,024 case passes (p50 172 ms), as most CI runs do. On a hosted VM, dm-log-writes and
slower flushes take more of the shared CPUs, which fits the intermittent failures. INF: the client's eight threads
poll 1,024 sockets each in a 0-1 ms loop and compete with Restate's threads; once Restate falls behind, the backlog
reaches the depth cap and cannot drain in the 10 s limit. The R640 runs already pin the client apart from the server
(`bench/b2.py`), so this aligns qualification with them.

## Reconciliation of the reproduced failure (FACT)
`bench/durability/restate_reconcile.py` on the 1,024/shared run's store and ack log: after every pending invocation
completed, all 4,024 accounts lie within START + acknowledged changes, widened by every change in doubt (answered in
doubt, or sent and never answered: resp_bench logs those as `d`). Store minus acknowledged sum = +864; 866 deposits
were sent and never answered. INF: this is consistent with unanswered deposits that applied, but not unique proof,
since per-account bounds that are independent of each other also permit one-sided effects of an uncertain transfer.
The CI failures' stores were not kept; whether they reconcile the same way stays UNRESOLVED.

## RS-08 m15: positive mark with seen_bad 20 (UNRESOLVED)
Run 49724673927, job 153176264754, pinned, at 8449d64: positive mark m15 failed with `seen_bad` 20,
`seen_above_acked` 0; load rc 0; 20/20 negatives rejected. FAILED stands. Not reproduced in 12 later RS-08 runs (6
pinned, 6 unpinned; 240 positive marks, 0 seen_bad; branch `claude/rs08-diag`, run 49732197438), nor in ~660
positive marks before pinning. Locally, `settled()` after kill -9 on 2 CPUs stayed stable for 20 s in 4 of 4 trials.
None of this separates (a) a Restate read answering from state not yet durable from (b) an incomplete replay read
by `settled()`, which takes two equal samples 1 s apart and does not by itself show every partition replayed.

Diagnostics added (the judge and its image are unchanged; each runs on a disposable copy):
- `restate_mark_diag.py` before every positive mark's check: with the service down, waits for partition readiness
  (metrics: active leaders = partitions, no unknown or nonzero applied-LSN lag), reads all balances twice 5 s apart,
  lists pending invocations, and prints each account below a pre-mark probe read with its history around the mark
  (pre-service evidence, `MARKDIAG pre-service`); then delivers and reads those accounts again (`MARKDIAG
  post-delivery`, separate, cannot explain m15 alone).
- `restate_reconcile.py load ...` wraps the qualification load: when it fails, the store is copied and reconciled
  before cleanup, so a failed load is reconciled against its own store.
