# B1 search postgres-0: PostgreSQL 18 PG-11 at 0% transfers (R640)

Card TB-B1 rev 3 (`docs/r640/TB_B1.md`), run on cody's go on 2026-12-12. Evidence: branch
`r640-dc1-b1-postgres-0` at cff7c0c, folder `bench/results/dc1-trackb/b1-r640-postgres-0/`.

## Result
**Capacity at SLO: 20,885 ops/s** (three confirmation runs passed), in one session (19:08 to about 19:40 UTC).

No B1 verdict exists until postgres-20 has run: the frozen rule needs both points.

## Runs (`runs.jsonl`, `status.txt`)
| # | Kind | ops/s | Verdict | read p99 (ns) | deposit p99 (ns) |
|---|---|---|---|---|---|
| 1 | bisect | 2,500 | pass | 98,304 | 245,760 |
| 2 | bisect | 5,000 | pass | 92,160 | 188,416 |
| 3 | bisect | 10,000 | pass | 86,016 | 286,720 |
| 4 | bisect | 20,000 | pass | 83,968 | 786,432 |
| 5 | bisect | 40,000 | fail | 83,968 | 7,733,248 |
| 6 | bisect | 28,284 | fail | 83,968 | 3,407,872 |
| 7 | bisect | 23,784 | fail | 83,968 | 1,998,848 |
| 8 | bisect | 21,810 | fail | 83,968 | 11,534,336 |
| 9 | bisect | 20,885 | pass | 83,968 | 851,968 |
| 10 | confirm | 20,885 | pass | 83,968 | 884,736 |
| 11 | confirm | 20,885 | pass | 83,968 | 835,584 |
| 12 | confirm | 20,885 | pass | 83,968 | 884,736 |

Every failure was on deposit p99 above 1 ms. All 12 runs: exit 0, 0 errors, 0 rejected, drained, 0 owed and at
most 3 in flight, conservation `ok` (1M accounts, 0 mismatches). The point has no probes.

## Checks against the card
- Identity: commit 25316b6 (main), dirty false; PostgreSQL 18.7-1.pgdg24.04+5, `postgres` sha256 df805747… and
  `resp_bench` sha256 ee826a11…, both equal to TB-S2's and TB-S3's.
- PG-11 applied: identity's effective configuration and each run's "effective settings" line show
  max_connections 300, shared_buffers 8GB, commit_delay 50, commit_siblings 5; `resp_bench` ran with conns=8.
- Host: 72 CPUs on `performance`, numa_balancing 0; idle baseline 1 flush or FUA request (jbd2). `sudo.txt`
  recorded.
- Server logs: no ERROR, PANIC or WARNING lines; the only FATAL lines are "terminating connection due to
  administrator command" at each run's shutdown.
- No deviation from the card was found.

## Observations (INF, not judged)
- The deposit tail decides PostgreSQL's capacity too: at the failing rates p99 jumps from under 1 ms to 2 to 12 ms,
  and the deposit p99.9 was about 26 ms even in a passing confirmation.
- TB-S3's 60,606 ops/s was a 30 s screening rate with no latency SLO, so it is not comparable with this capacity.
