# TB-S3 result: R640 PostgreSQL B1 tuning screens PG-01..PG-12

Card `docs/r640/TB_SCREEN_PG.md` (TB-S3), run 2026-12-11 00:58 to 01:14 UTC at 1478458 (#255), kernel
6.8.0-151-generic. cody authorized B1 on 2026-12-10 (`docs/handoff/TRACK_B_B1_Resume_Owner_Decision.md`). Evidence:
branch `r640-dc1-screen-pg` (66a4120), `bench/results/dc1-trackb/screen-r640-pg/`. Screens decide nothing about B1
or its SLOs.

## Result: COMPLETE; best screen PG-11, 60,606 ops/s
`status.txt` ends `COMPLETE`, `runner exit 0`. All 12 loads exited 0, there was no `screen none`, and nothing
stopped the runner. The evidence shows no deviation from the card.

| ID | conns per thread | wal_buffers 64MB | commit_delay 50 / siblings 5 | screen ops/s | flush or FUA in 10 s | of which `postgres` |
|---|---|---|---|---|---|---|
| PG-01 | 2 | no | no | 49,566 | 67,545 | 67,491 |
| PG-02 | 2 | yes | no | 49,114 | 65,671 | 65,617 |
| PG-03 | 2 | no | yes | 48,526 | 39,913 | 39,858 |
| PG-04 | 2 | yes | yes | 48,497 | 40,316 | 40,262 |
| PG-05 | 4 | no | no | 57,289 | 45,842 | 45,820 |
| PG-06 | 4 | yes | no | 56,513 | 44,033 | 44,011 |
| PG-07 | 4 | no | yes | 58,970 | 29,341 | 29,317 |
| PG-08 | 4 | yes | yes | 58,936 | 28,175 | 28,148 |
| PG-09 | 8 | no | no | 59,789 | 27,246 | 27,224 |
| PG-10 | 8 | yes | no | 58,076 | 26,390 | 26,370 |
| PG-11 | 8 | no | yes | **60,606** | 17,876 | 17,808 |
| PG-12 | 8 | yes | yes | 60,101 | 17,900 | 17,878 |

All 12 use `max_connections` 300 and `shared_buffers` 8GB, with the load at B1's 20% transfer point
(`--transfer 20 --reads 50`). The screen rate counts acknowledged deposits and transfers only; reads are not in the
ack log. Idle baseline (10 s, nothing of ours running): 19 requests queued, 1 flush, from `jbd2`.

## Findings
- FACT, identity: passed 12 of 12.
  - `dirty` is false, and the pins equal `pins.json`.
  - The effective settings equal each entry.
  - `postgres sha256` (df805747…) and `resp_bench sha256` (ee826a11…) equal TB-S2's R640 records.
  - `ldd` shows `libpq.so.5`.
  - `host.txt`: 72 CPUs `performance`, `numa_balancing` 0.
  - `sudo.txt` holds the passwordless rule for `bench/root_prep.sh`, per cody's 2026-12-06 decision.
- FACT, blktrace gate: met for all 12. Each 10 s sample shows 17,876 to 67,545 flush or FUA requests, more than
  99% of them from `postgres`, against 1 at idle. The 1M accounts took 8.8 to 15.2 s, so every sample (taken 20 s
  after the start) fell in the warm-up and window.
- FACT, end state: every screen ended with 8,177 to 8,189 operations in doubt, which is the closed loop's in-flight
  bound (8 × 1,024). The server logs hold no ERROR or PANIC. Their only FATAL lines are the start-up probe's
  "starting up" and the shutdown's "terminating connection due to administrator command".
- FACT, connections: more connections per client thread gave more throughput (2 < 4 ≤ 8). `commit_delay` cut flushes
  by about a third, and its effect on throughput was within about 3% either way. `wal_buffers` 64MB changed
  throughput by less than 3%.
- INF, top four: PG-11, PG-12, PG-09 and PG-07 lie within 2.7% of each other. That difference is in the range a
  single 30 s screen can vary by run to run, which these screens did not measure.

## Selection, for Codex's confirmation
Under the frozen rule ("the best one counts", tuning budget) and runner choice RC-B1 2 (PR #252), **PG-11** counts
for B1: 8 connections per client thread, `commit_delay` 50 with `commit_siblings` 5, and `wal_buffers` at its
default. Card TB-B1 runs the PostgreSQL searches only after a revision writes `CFG=PG-11`, once Codex confirms it.
