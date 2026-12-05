# TB-S2 result: R640 PostgreSQL outbox tuning screens OB-01..OB-12

Card `docs/r640/TB_SCREEN_OUTBOX.md` rev 2, run 2026-12-05 00:43 to 00:58 UTC at 328ecca (#229), kernel
6.8.0-151-generic. Evidence: branch `r640-dc1-screen-ob` (8dd3b06), `bench/results/dc1-trackb/screen-r640-ob/`.
Screens decide nothing about B2 or its SLOs.

## Result: COMPLETE
`status.txt` ends `COMPLETE`, `runner exit 0`. All 12 loads exited 0; no `screen none`; nothing stopped the runner.
No deviation from the card was reported, and none shows in the evidence.

| ID | workers | batch | commit_delay 50 / siblings 5 | screen ops/s | flush or FUA in 10 s | of which `postgres` |
|---|---|---|---|---|---|---|
| OB-01 | 2 | 100 | no | 46,964 | 38,933 | 38,866 |
| OB-02 | 2 | 100 | yes | **48,921** | 25,124 | 25,049 |
| OB-03 | 2 | 1,000 | no | 43,549 | 37,332 | 37,265 |
| OB-04 | 2 | 1,000 | yes | 45,410 | 23,291 | 23,225 |
| OB-05 | 4 | 100 | no | 32,839 | 30,338 | 30,264 |
| OB-06 | 4 | 100 | yes | 34,817 | 19,738 | 19,668 |
| OB-07 | 4 | 1,000 | no | 33,467 | 30,621 | 30,546 |
| OB-08 | 4 | 1,000 | yes | 34,823 | 20,144 | 20,066 |
| OB-09 | 8 | 100 | no | 21,867 | 25,499 | 25,479 |
| OB-10 | 8 | 100 | yes | 23,010 | 18,223 | 18,203 |
| OB-11 | 8 | 1,000 | no | 21,992 | 25,587 | 25,568 |
| OB-12 | 8 | 1,000 | yes | 22,845 | 17,785 | 17,763 |

All: 4 connections per client thread, `max_connections` 300, `shared_buffers` 8GB, idle sleep 1 ms. Idle baseline
(10 s, nothing of ours running): 0 requests queued.

## Findings
- FACT: identity passed 12 of 12, `dirty` false, pins equal `pins.json`; `postgres sha256` equals TB-ID's R640 value
  (all 48 records), `resp_bench sha256` equals TB-S1's; `ldd` shows `libpq.so.5`. `host.txt`: 72 performance,
  `numa_balancing` 0 (first screen with recorded host state).
- FACT: the 1M accounts took 10.3 to 10.6 s, so each 10 s blktrace sample (20 s after start) fell in the warm-up and
  window, not in account creation as in TB-S1.
- FACT: more than 99% of the flushes came from `postgres` processes (19 to 78 from `jbd2`), against 0 idle. Unlike
  TB-S1, the database's own syncs are seen directly: WAL segments are preallocated, so `fdatasync` needs no journal
  commit. The blktrace gate is met for all 12.
- FACT: every screen ended with 8,183 to 8,192 operations in flight. The only FATAL lines in the server logs are the
  shutdown's (one per outbox worker, plus autovacuum).
- FACT: the screen counts committed debits only. Throughput falls as workers rise (2 > 4 > 8), as in the local test:
  workers share the 8 server cores with the debit backends. How far each configuration's credits fell behind is not in
  the evidence (the ack logs and outbox stayed in scratch on the R640).
- INF: `commit_delay` raised throughput by 1 to 6% and cut flushes by a third (group commit).
