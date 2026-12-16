# Restate qualification collapse at 1,024 connections (RS-09..RS-12)

**Status:** fix proposed (pin client and server to separate CPUs in `bench/durability/qualify.py`). The failed
qualifications stay FAILED. No criterion, threshold, rate, connection count or tuning configuration changes.

## Symptom (FACT, CI logs)
21 of 21 Restate qualification failures since 2026-12-06 are RS-09..RS-12 (`conns` 1,024 per thread, 8 threads,
8,192 HTTP connections); RS-01..RS-08 (64 or 256) never failed in 16 runs. Each failure: latency p50 4-32 s from
the start, 623-946 ops/s achieved, not drained, ~2,040 requests in flight at the window end (the client's depth cap,
8 x 256), 100% probe misses, `verify FAILED` with the store sum *above* the client's expected sum, so `restate.py
load` exits 1 and `dlw.py` reports `dlw_rc 1` although 20/20 marks pass and 20/20 negatives are rejected. Passing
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
were sent and never answered. So the positive discrepancy is unanswered deposits that applied, in this
reproduction. The CI failures' ack logs were not kept; this PR uploads the ack log and server log on a failed
qualification so the same reconciliation can be done on them. Whether the CI runs reconcile the same way stays
UNRESOLVED until a failure's logs are reconciled.
