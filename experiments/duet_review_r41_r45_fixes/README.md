# Duet review: Fable's fixes for AFR-R-41 to AFR-R-45

Baseline main: 1b9ab58 (fixes built from their own heads). Main is now 9656765 (docs only since).
Reviewer: Claude Duet. Every result below is a single run on loopback, Release build, Ninja, Linux.

| Item | Commit reviewed | Verdict |
|---|---|---|
| #293 AFR-R-44 (short or zero sequenced prefix) | cee0ef89 | APPROVE |
| #294 AFR-R-45 (refused --standby demotes a primary) | 569353c8; head now 35535e2, src/ and tests/ identical | APPROVE |
| claude/project-thread-6mxrs6 AFR-R-42 (stray replication connects) | 38b22487 | APPROVE, with a limit (below) |
| claude/project-thread-qmt3kr AFR-R-41 + AFR-R-43 (unread output, half-close) | 9c4e4e4f | FINDINGS: Q1 |

## What was run

- Each fix's own ctest targets: all pass (#293: test_net, bench_rate, bench_verify; #294: test_replication,
  test_lease_authority; qmt: test_net, test_conn_set, two benches; r42: test_replication, test_afr_r42, test_lease_witness).
- Main's reproducers in experiments/afr_r41_r45 against each fix (raw output: results/reproducers_on_fixes.txt):
  - F5b on #293: 0, 8 and 15 byte prefixes all get E_BAD_ARGS (4); client_id 0 deposits get [4,4], balance unchanged; client_id 77 replays. CONFIRMED fixed.
  - F6 on #294: wrong authority and lone primary are refused and stay primary with their data across restart; correct authority still demotes (by design). CONFIRMED fixed.
  - F3 on qmt: 40 never-reading clients, 2.1 MB RSS each (26 MB before), 0.22 s CPU per 3 s idle, others served. CONFIRMED fixed.
  - F5a on qmt: all 20 CREATE answers delivered after half-close. CONFIRMED fixed.
  - F4 on r42: stray connect every 50 ms / 2 ms, max create latency 3 / 31 ms, link live=1 throughout, 0 of 11740 acknowledged creates missing. CONFIRMED fixed.

## Q1 (CONFIRMED): the qmt connection cap lets 1024 idle sockets lock out every new client

Source: src/net/conn_set.cpp:24 `kMaxConns = 1024`, and :92 `if (conns_.size() >= kMaxConns)` closes the newcomer.
There is no idle or first-byte deadline, so a held connection keeps its slot for as long as the peer wants.

Repro (probes/p41_slots.py, run from experiments/afr_r41_r45 with `SNC_BUILD=<build>`; one shard, ulimit -n 20000):

| Build | Held connections | New client |
|---|---|---|
| 9c4e4e4f | 1022 idle | answered, status 0 |
| 9c4e4e4f | 1024 idle | connection reset, also after 10 s and after 60 s held |
| 9c4e4e4f | 1100 half-closed, never reading | connection reset, also after 10 s |
| base 61e5b3d (no cap) | 1100 idle | answered, status 0 |
| base 61e5b3d | 1100 half-closed, never reading | timed out at first, answered 10 s later |

Expected: an unauthenticated peer holding idle sockets should not be able to refuse service to everyone else.
Actual: one host with 1024 idle TCP connections per shard port refuses all new clients, with a reset and no error frame, for as long as it holds them.

This is the trade I flagged as note 2 in the PR #289 review: a cap alone moves the problem. The fix does
stop the memory and CPU growth (F3), so the old failure is gone; Q1 is a new, cheaper one (no data sent).

Corrective direction (HYPOTHESIS, not built): add a deadline for connections that have sent no complete
request, and evict an idle or over-soft-limit connection instead of refusing the newest; optionally a
per-source-address limit. Redis does the first two (client timeout, output buffer limits); nginx-style
servers use a header/read timeout.

## 6mxrs6 limit (UNRESOLVED)

The design worry from my #289 note 3 was that oldest-first eviction of 4 pending handshakes could evict a
reconnecting primary before its Hello. I could not make it happen on loopback: killing and restarting the
primary under 1 to 32 threads of connect-and-close strays (up to ~1090 connects/s) and 64 or 256 threads
of strays that hold for 0.5 s, the primary re-linked within about 0.1 s every time and a synchronous create
succeeded (probes/p42_reconnect*.py). Loopback delivers the Hello within microseconds, so this does not
show the result on a high-latency link. I did not run netem.

## Limits

- Single runs; no repeat counts or timing distributions.
- Loopback only, one shard, Linux.
- #286 head moved to a98fd5d9 (a merge of main); my APPROVE names 84ce492 and I have not re-reviewed a98fd5d9.
