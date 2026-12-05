# B2 result: Restate RS-02 on the R640

Card `docs/r640/TB_B2.md` rev 4 (authorized by cody 2026-12-05 22:10 UTC), one session 2026-12-05 22:28 to 23:06 UTC
at 25967f1, kernel 6.8.0-151-generic. Evidence: branch `r640-dc1-b2-restate` (cc9ee20),
`bench/results/dc1-trackb/b2-r640-restate/`. Criteria: `CRITERIA.md` B2 with amendment 1.

## Result: DONE, capacity below 2,500 ops/s; recovery not comparable
`status.txt`:
```
session 2026-12-05T22:28:46Z restate RS-02
bisect 2500 ops/s 120 s: fail (misses 603 > 6)  rc 0  probed 603 misses 603
DONE capacity below 2,500 ops/s: the bisection step at 2,500 failed (fail); recovery not run: no capacity was measured, so 80% of it is undefined (not comparable)
session exit 0
```
Under the frozen procedure the first bisection step at the 2,500 ops/s floor decides: it failed, so no further step,
confirmation or recovery run was made. Per I1, RS-02 has no B2 capacity and its recovery is not comparable (never a
PASS).

## The run (FACT, `run001-bisect-2500-222848.txt`, `runs.jsonl`)
| Measure | Value |
|---|---|
| Offered / achieved | 2,500 / 2,500 ops/s, 120 s window; 299,962 of 300,000 completed in window; drained; 37 in flight at end |
| Errors, rejections | 0, 0 |
| Settlement probes | 603 probed (A1 bisection minimum 527), 603 missed the 10 ms SLO + 1 ms grace (allowed 6); 0 skipped |
| Probe read latency | p50 19.9 ms, p95 47.2 ms, p99 79.7 ms, max 104.5 ms |
| Transfer latency (ack) | p50 19.4 ms, p95 46.1 ms, p99 69.2 ms, p99.9 102.8 ms, max 160.4 ms |
| Open-loop schedule | lateness p99 11.3 µs; 9 sends over 1 ms late |
| Conservation | 1,001,024 accounts, 0 mismatches, in doubt 0, sum as expected: ok |
| Account creation | 118.8 s (not in the window) |

## Validity checks
- FACT: identity passed, `dirty` false, commit 25967f1, `config` RS-02 with effective settings 24 partitions, RocksDB
  8.0 GiB, every `rocksdb-disable-wal*` false. `restate-server`, `snc-restate` and `resp_bench` sha256 equal TB-S1's
  (`r640-dc1-screen-rs`); `restate-server` equals `pins.json`.
- FACT: host record 72 CPUs `performance`, `numa_balancing 0`; idle baseline 0 queued, 0 flush or FUA.
- FACT: the miss count is far from the threshold (603 of 603, allowed 6), so neither the old (600) nor the amended
  (527) probe minimum, nor the three-sigma tolerance, could change this verdict.
- INF: the misses are not a probe artifact. The transfer acknowledgements themselves have p50 19.4 ms, above the
  10 ms SLO; a probe reads after the deadline, so it cannot see settlement earlier than the acks.
- INF: consistent with TB-1 (RS-01 missed every probe at 2,500 ops/s). TB-S1's 3,757 ops/s for RS-02 was a throughput
  screen without the SLO and says nothing against this.

## Not decided here
What this means for the B2 comparison (SNC and OB-02 still to run, in that order) is for Codex and cody. No
substitution of another RS configuration without an authorized amendment (Codex, #232).
