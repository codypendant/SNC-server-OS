# B1 search snc-20: SNC Profile A at 20% transfers (R640)

Card TB-B1 rev 3 (`docs/r640/TB_B1.md`), with amendment A3, run on cody's go on 2026-12-12. Evidence: branch
`r640-dc1-b1-snc-20` at 2bb5635, folder `bench/results/dc1-trackb/b1-r640-snc-20/`.

## Result
**Capacity at SLO: 106,576 ops/s** (three confirmation runs passed), in one session (17:23 to about 18:05 UTC).

This is one of the four B1 capacities. No B1 verdict exists until PostgreSQL PG-11 has run both points.

## Runs (`runs.jsonl`, `status.txt`)
| # | Kind | ops/s | Verdict | read p99 (ns) | deposit p99 (ns) | probes | misses (limit) |
|---|---|---|---|---|---|---|---|
| 1 | bisect | 2,500 | pass | 28,672 | 376,832 | 582 | 1 (5) |
| 2 | bisect | 5,000 | pass | 26,624 | 401,408 | 1,204 | 4 (12) |
| 3 | bisect | 10,000 | pass | 30,720 | 557,056 | 2,455 | 9 (24) |
| 4 | bisect | 20,000 | pass | 51,200 | 638,976 | 4,739 | 19 (47) |
| 5 | bisect | 40,000 | pass | 71,680 | 802,816 | 9,620 | 77 (96) |
| 6 | bisect | 80,000 | pass | 83,968 | 868,352 | 19,202 | 173 (192) |
| 7 | bisect | 160,000 | fail | 98,304 | 1,572,864 | 38,374 | 424 (383) |
| 8 | bisect | 113,137 | pass | 88,064 | 786,432 | 27,157 | 184 (271) |
| 9 | bisect | 134,543 | fail | 90,112 | 5,373,952 | 32,221 | 424 (322) |
| 10 | bisect | 123,377 | pass | 92,160 | 819,200 | 29,579 | 179 (295) |
| 11 | bisect | 128,839 | fail | 92,160 | 7,077,888 | 30,859 | 454 (308) |
| 12 | confirm | 123,377 | pass | 92,160 | 835,584 | 29,579 | 181 (295) |
| 13 | confirm | 123,377 | fail | 92,160 | 6,684,672 | 29,579 | 425 (295) |
| 14 | confirm | 117,501 | fail | 90,112 | 4,325,376 | 28,174 | 342 (281) |
| 15 | confirm | 111,905 | fail | 88,064 | 6,160,384 | 26,861 | 373 (268) |
| 16 | confirm | 106,576 | pass | 86,016 | 802,816 | 25,565 | 158 (255) |
| 17 | confirm | 106,576 | pass | 90,112 | 802,816 | 25,565 | 157 (255) |
| 18 | confirm | 106,576 | pass | 90,112 | 819,200 | 25,565 | 163 (255) |

Every failure is recorded on deposit p99 above 1 ms, which the runner checks first. Each failed run also had probe
misses above its limit. All 18 runs: exit 0, 0 errors, 0 overloaded, 0 rejected, drained, 0 owed and at most 37 in
flight, conservation `ok`, 0 skipped probes, probe reads within 3.0% of 0.2% of offered operations.

## Checks against the card
- Identity: commit 25316b6 (main), dirty false, no SNC-relevant change since the freeze 833ef22. `b1.py` sha256
  fe9ef198… equals main's.
- Host: 72 CPUs on `performance`, numa_balancing 0; idle baseline 1 flush or FUA request (jbd2). `sudo.txt`
  recorded.
- Server logs: no error, fatal or panic lines.
- No deviation from the card was found.

## Amendment A3 in this search (FACT)
- The 2,500 ops/s step drew 582 probes, valid under A3 (at least 527) and invalid under the frozen 600. Without A3
  the search would have ended UNRESOLVED at that step, as `TRACK_B_B1_Probe_Amendment_Proposed.md` predicted.
- The draws at 2,500, 5,000 and 10,000 ops/s (582, 1,204, 2,455) equal the counts measured in a cloud container
  before the run, which confirms the fixed draw. No other run was near a minimum: every confirmation had at least
  25,565 probes.

## Observations (INF, not judged)
- Run 13 failed at 123,377 after runs 10 and 12 passed at that rate with the same probe draw. Near the boundary the
  deposit tail varies from run to run; the frozen step-down handled it as written.
