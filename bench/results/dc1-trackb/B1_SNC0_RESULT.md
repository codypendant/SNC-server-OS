# B1 search snc-0: SNC Profile A at 0% transfers (R640)

Card TB-B1 rev 3 (`docs/r640/TB_B1.md`), run on cody's go on 2026-12-12. Evidence: branch `r640-dc1-b1-snc-0` at
c364f4a, folder `bench/results/dc1-trackb/b1-r640-snc-0/`.

## Result
**Capacity at SLO: 214,323 ops/s** (three confirmation runs passed), in one session (16:11 to 16:52 UTC).

This is one of the four B1 capacities. No B1 verdict exists until the PostgreSQL PG-11 search at 0% completes, and
the frozen rule needs both points.

## Runs (`runs.jsonl`, `status.txt`)
| # | Kind | ops/s | Verdict | read p99 (ns) | deposit p99 (ns) |
|---|---|---|---|---|---|
| 1 | bisect | 2,500 | pass | 27,136 | 352,256 |
| 2 | bisect | 5,000 | pass | 25,600 | 335,872 |
| 3 | bisect | 10,000 | pass | 24,576 | 475,136 |
| 4 | bisect | 20,000 | pass | 28,672 | 573,440 |
| 5 | bisect | 40,000 | pass | 57,344 | 655,360 |
| 6 | bisect | 80,000 | pass | 73,728 | 786,432 |
| 7 | bisect | 160,000 | pass | 90,112 | 983,040 |
| 8 | bisect | 320,000 | fail | 116,736 | 6,815,744 |
| 9 | bisect | 226,274 | pass | 102,400 | 835,584 |
| 10 | bisect | 269,087 | fail | 112,640 | 13,107,200 |
| 11 | bisect | 246,754 | fail | 108,544 | 4,194,304 |
| 12 | bisect | 236,292 | pass | 106,496 | 851,968 |
| 13 | confirm | 236,292 | fail | 102,400 | 29,884,416 |
| 14 | confirm | 225,040 | fail | 106,496 | 29,884,416 |
| 15 | confirm | 214,323 | pass | 104,448 | 851,968 |
| 16 | confirm | 214,323 | pass | 100,352 | 835,584 |
| 17 | confirm | 214,323 | pass | 98,304 | 819,200 |

Every failure was on deposit p99 above 1 ms. All 17 runs: exit 0, 0 errors, 0 overloaded, 0 rejected, drained,
backlog 0 owed and at most 69 in flight, conservation `ok` (1M accounts, 0 mismatches). The point has no probes.

## Checks against the card
- Identity: commit 25316b6 (main), dirty false, no SNC-relevant change since the freeze 833ef22. `b1.py` sha256
  fe9ef198… equals main's.
- Host: 72 CPUs on `performance`, numa_balancing 0; idle baseline 1 flush or FUA request (jbd2). `sudo.txt`
  recorded.
- Server logs: no error, fatal or panic lines.
- No deviation from the card was found.

## Observations (INF, not judged)
- The two failed confirmations at 236,292 and 225,040 had deposit p99 of about 29.9 ms each, after a bisection pass
  at 236,292 (852 µs). The boundary sits where deposit tail latency starts to jump; the frozen step-down rule
  handled it as written.
