# B1 search postgres-20: PostgreSQL 18 PG-11 at 20% transfers (R640)

Card TB-B1 rev 3 (`docs/r640/TB_B1.md`), with amendment A3, run on cody's go on 2026-12-12. Evidence: branch
`r640-dc1-b1-postgres-20` at 684d949, folder `bench/results/dc1-trackb/b1-r640-postgres-20/`.

## Result
**Capacity at SLO: 11,325 ops/s** (three confirmation runs passed), in one session (20:02 to about 20:34 UTC).

## Runs (`runs.jsonl`, `status.txt`)
| # | Kind | ops/s | Window (s) | Verdict | read p99 (ns) | deposit p99 (ns) | probes | misses (limit) |
|---|---|---|---|---|---|---|---|---|
| 1 | bisect | 2,500 | 120 | pass | 102,400 | 286,720 | 586 | 3 (5) |
| 2 | bisect | 5,000 | 120 | pass | 96,256 | 208,896 | 1,201 | 10 (12) |
| 3 | bisect | 10,000 | 120 | pass | 90,112 | 450,560 | 2,458 | 18 (24) |
| 4 | bisect | 20,000 | 120 | fail | 88,064 | 3,866,624 | 4,740 | 57 (47) |
| 5 | bisect | 14,142 | 120 | fail | 90,112 | 1,867,776 | 3,390 | 34 (33) |
| 6 | bisect | 11,892 | 120 | pass | 88,064 | 720,896 | 2,883 | 26 (28) |
| 7 | bisect | 12,968 | 120 | fail | 88,064 | 1,245,184 | 3,119 | 31 (31) |
| 8 | bisect | 12,418 | 120 | fail | 90,112 | 14,942,208 | 3,006 | 38 (30) |
| 9 | confirm | 11,892 | 127 | fail (misses) | 90,112 | 540,672 | 3,038 | 33 (30) |
| 10 | confirm | 11,325 | 133 | pass | 88,064 | 507,904 | 3,037 | 30 (30) |
| 11 | confirm | 11,325 | 133 | pass | 88,064 | 516,096 | 3,037 | 19 (30) |
| 12 | confirm | 11,325 | 133 | pass | 88,064 | 499,712 | 3,037 | 25 (30) |

Runs 4, 5, 7 and 8 failed on deposit p99 (checked first). Run 9 failed on settlement misses alone. Run 10 passed at
exactly its miss limit (30 of 3,037). All 12 runs: exit 0, 0 errors, 0 rejected, drained, 0 owed and 0 in flight,
conservation `ok`, 0 skipped probes, probe reads within 2.5% of 0.2% of offered operations. Confirmations at 11,892
and 11,325 ops/s used the stretched windows the frozen rule gives (127 s and 133 s), and drew 3,038 and 3,037 probes,
above both A3's 2,836 and the frozen 3,000.

## Checks against the card
- Identity: commit 25316b6 (main), dirty false; `postgres` sha256 df805747… and `resp_bench` sha256 ee826a11…, equal
  to TB-S2's and TB-S3's.
- PG-11 applied: identity's effective configuration and each run's "effective settings" show max_connections 300,
  shared_buffers 8GB, commit_delay 50, commit_siblings 5; `resp_bench` ran with conns=8. The client printed the mix
  `transfer=20% reads=50% of the rest`, the same 40/40/20 that `net_bench` printed for snc-20.
- Host: 72 CPUs on `performance`, numa_balancing 0; idle baseline 1 flush or FUA request (jbd2). `sudo.txt` recorded.
- Server logs: no ERROR, PANIC or WARNING lines; the only FATAL lines are the shutdown "terminating connection due
  to administrator command".
- No deviation from the card was found. See `docs/handoff/TRACK_B_B1_Results_For_Review.md` for one deviation from
  the frozen window rule across systems (SNC's confirmation windows at this point).
