# AFR-R-36 implementation vs main: CP-1A index-mix comparison (preregistration)

Committed before any data. Design section 5 asks for this before merge; Codex's gate asks for it before any claim of
acceptable overhead.

## What is compared

- **A (main):** `origin/main` at 911c8291, RelWithDebInfo.
- **B (fix):** branch `claude/afr-r36-index-fix` at the commit that adds this file, RelWithDebInfo.
- Same host (the 4-vCPU dev VM), same data directory filesystem, same flags. Not R640 evidence.

## Shape

- Server: `snc_server --shards 2 --cpus 0,1 --objects 200000 --data-dir <fresh dir on /tmp>` (LOCAL_DURABLE, WAL on,
  no standby, no checkpoint).
- Client: `net_bench --threads 2 --cpus 2,3 --objects 200000 --mix read=70,deposit=15,transfer=10,index=5`
  (the CP-1A mix, `bench/pilot_plan.json`).
- Closed loop: `--depth 16 --seconds 20`.
- Open loop: `--rate R --warmup 3 --seconds 20`, where R is 50% of A's median closed-loop total ops/s from this same
  campaign, rounded down to 1,000.
- Order: 5 rounds; in each round A then B for odd rounds and B then A for even rounds; closed loop first, then open loop.
  Fresh data directory every run. 20 runs in all.
- Recorded per run: net_bench output; the server's exit summary; for B, index parts answered and held
  (`index parts N held M` per shard).

## Metrics and rules (fixed now)

1. **Throughput.** Closed-loop total ops/s, median of 5. PASS if B >= 0.95 x A.
2. **Non-index latency.** Open-loop total p99 over all kinds. PASS if B <= 1.10 x A.
3. **Index latency.** Open-loop index p99. Expected to rise: on main a lookup of an object with an undurable change
   answers at once (wrongly, without it); on B it waits for that commit, the same wait a durable deposit pays. PASS if
   B's index p99 <= 1.10 x max(A's index p99, A's deposit p99).
4. **Correctness signal.** `empty` index answers (a loaded account's email answered with no IDs). Reported for both;
   every one on A is an AFR-R-36 wrong answer. B must have 0.
5. **Share held.** B: held parts / parts, per run. Reported, not judged.

Medians of the 5 runs; the spread (min-max) reported beside each. If any rule fails, the result is FAIL for that rule
and is reported as such; nothing is rerun or retuned. A run that errors (server or client exit not 0, any `errors`
above 0) is VOID and rerun once in its slot; a second VOID makes the comparison INCOMPLETE.

## Limits

Two server cores and two client cores on one VM: neighbours share caches and the host is noisy (earlier dev-VM runs
showed 7-16% spread). Unique emails, so key changes are rare; the shared-key worst case is not covered here (design
section 5 names it).
