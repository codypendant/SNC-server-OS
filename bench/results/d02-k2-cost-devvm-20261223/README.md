# K2 watermark cost, dev VM dry run (exploratory)

**EXPLORATORY.** Cloud dev container (4 vCPU, virtio disk), not the R640. A dry run of `bench/k2_cost.py`
to check that the runner works; 3 reps of 5 s instead of the card's 7 of 10, CPUs 0-2 shared with
everything else. Nothing is decided from it.

Arms: `main` = f07da313 plus test-only commits (PR 607), `k2` = the K2 branch. 2 shards, durable deposits,
net_bench closed loop, 1 thread.

| depth | main ops/s, p99 | k2 ops/s, p99 | throughput ratio | p99 ratio |
|---|---|---|---|---|
| 1 | 2,268, 1.15 ms | 1,795, 1.38 ms | 0.791 | 1.20 |
| 12 | 40,606, 0.89 ms | 26,680, 1.48 ms | 0.657 | 1.67 |

On this disk the second synced write per flush costs far more than the gate 3 limits (0.90x, 1.10x). The
acknowledgement waits for two device syncs in a row, so each flush's latency roughly doubles; at depth 12 that
also halves how much group commit can batch. Whether the R640's SAS SSD behaves the same is gate 3's question.
`k2_cost.json` has every run.
