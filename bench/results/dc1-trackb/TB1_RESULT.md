# TB-1 result: Restate's settlement probe read under the B2 workload (card `docs/r640/TB1_RESTATE_PROBE_READ.md`)

The raw output is on branch `r640-dc1-tb1`, commit 09bcaf7, in `bench/results/dc1-trackb/tb1-r640-restate-read/`. It
was taken on 2026-12-04 from 18:25 UTC, kernel 6.8.0-149-generic, at main ad3e66b, Restate tuning RS-01 (64 ingress
connections per client thread, 24 partitions, 2 GiB RocksDB memory). Scratch data `/srv/snc-data/dc1-tb1` (7.8 GB) is
kept on the R640. Labels follow `docs/ENGINEERING_PRINCIPLES.md`. These are not comparative results.

## Outcome
`status.txt`: `rate 2500 exit 0`, `rate 5000 exit 1`, `INCOMPLETE: load at rate 5000 exited 1`. The runner failed
closed as designed.

| | 2,500 ops/s, 600 s | 5,000 ops/s, 300 s |
|---|---|---|
| achieved | 2,500 ops/s, 1,499,953 of 1,500,000 in window | 3,335 ops/s, 1,058,838 of 1,500,000 issued |
| in flight at end, drained | 45, yes | 8,190, no |
| client lateness p99 | 32 µs (81 ops late over 1 ms) | 98.8 s |
| transfer ack p50 / p99 | 25.2 ms / 83.9 ms | 49.4 s / 100.9 s |
| probe read p50 / p99 | 25.2 ms / 86.0 ms | 49.4 s / 98.8 s |
| probes, misses | 3,090 (n_min met), 3,090 (100%) | 2,146 (below n_min), 2,146 (100%) |
| verify | 0 mismatches, sum ok | 16,175 mismatches, sum ok, FAILED |

Latencies are from each operation's intended send time, so they include any client-side wait.

## 1. Why every probe misses at 2,500 ops/s
A probe is settled only if (a) the probed transfer's reply arrives by intended send + 11 ms, and (b) one read of the
target, sent at + 10 ms, answers within 1 ms with every earlier probe credit (`CRITERIA.md`, g = SLO/10).
- FACT: the client kept up. Lateness p99 was 32 µs and 45 ops were in flight at the end. About 63 calls in flight
  (2,500/s × 25 ms) over 512 write connections means a connection carries a new call about every 200 ms, so calls do
  not queue behind each other on one HTTP/1.1 connection. Probe reads have their own connections, and this workload
  has no other reads. The 25 ms is on Restate's side of the socket.
- FACT: transfer reply p50 is 25.2 ms. At least half of all probes fail (a) alone.
- FACT: probe read p50 is 25.2 ms against a 1 ms allowance. At least half fail (b) alone. The shared `get` handler is
  an invocation through the ingress. Its latency matches the transfer's, which fits Restate routing every invocation
  through its log (INF).
- Checked for an accounting defect (FACT, local run in the cloud container, not the R640, 10,064 accounts, 50 ops/s,
  same client and service). With SLO 10 ms and g = 1 ms: 95 probes, 100% misses. Transfer p50 was 4.8 ms and probe
  read p50 4.1 ms, both above the 1 ms allowance. With SLO 200 ms and g = 100 ms on the same setup: 95 probes,
  0 misses. The miss accounting counts settled probes as settled, and the misses follow from read latency above g.
- INF: on this evidence, Restate's application read through the ingress takes milliseconds even unloaded, so with
  g = 1 ms it misses at any rate. The unloaded read latency on the R640 is not measured (UNRESOLVED). The container's
  disk is not the R640's.

## 2. Why 5,000 ops/s did not hold
- FACT: the client reached its depth limit. 8,190 calls were in flight at the end, which is 8 threads × 1,024 minus
  2. Only 1,058,838 of 1,500,000 calls were issued, and lateness reached 98.8 s. RS-01 on this host completed about
  3,335 to 3,447 ops/s with 512 connections.
- UNRESOLVED: whether the limit is Restate's CPU on the 8 server cores, or concurrency capped by 512 one-at-a-time
  HTTP/1.1 connections. No CPU data was taken. Tuning entries RS-05..RS-12 (256 and 1,024 connections) are where the
  frozen plan explores this.
- The 16,175 mismatches are the 8,190 calls still in flight, not loss (INF, strong):
  - The run stops at the drain deadline. Calls without a reply are counted neither as applied nor as in doubt
    (`in_doubt 0`), but Restate applies them later, before the two quiet verify scans. Each one leaves its source one
    credit low and its target one credit high.
  - Sum check: conserving transfers keep the sum exact, and it is.
  - Count check: in 40 seeded simulations, 8,190 uniform transfers among 1M accounts give 16,146 to 16,233 accounts
    off (mean 16,181). The observed count is 16,175.
  - What this cannot exclude: an acknowledged transfer lost in full also keeps the sum. It would push the source high
    and the target low, the opposite direction. The direction is not recorded. Reading the kept scratch data could
    settle it, but that needs a Restate start on the R640, which the count match does not justify.
  - A small harness gap follows: verify reports unanswered calls as mismatches instead of in doubt. The run is invalid
    either way (`drained no`), so no result changes. A fix would be a change after the freeze and is not made here.

## 3. What this means under the frozen criteria (nothing changed)
- Gate 2 in `docs/handoff/TRACK_B_Criteria_Freeze.md` asks for TB-1's result to be reported, not used to pick a read.
  This file reports it. The read stays the shared `get` handler, and Restate takes the misses (`FREEZE_PROPOSAL.md`).
- At 2,500 ops/s, RS-01 fails the B2 SLO: misses are 100% against a pass of at most floor(0.01 n), and settlement p99
  is far above 10 ms. Under the "Low rate" row, Restate's capacity at SLO in that configuration is "below 2,500". The
  B2 verdict stands only if it holds over 0 to 2,500, and is UNRESOLVED otherwise.
- INF: if Restate's ingress read cannot answer in 1 ms at any rate, its B2 capacity at SLO is effectively zero in
  every configuration. The B2 ratio then turns on SNC meeting its own SLO and on time to settle after recovery, not
  on Restate's throughput. This follows from the frozen g = 1 ms and the frozen read choice. It is a property of the
  comparison that every B2 result must state, not a reason to change either.

## Codex's assessment (2026-12-04, `docs/handoff/TRACK_B_TB1_Codex_Assessment.md`)
Evidence ACCEPTED; TB-1 INCOMPLETE as reported. Every use of this result carries Codex's required interpretation:
1. RS-01 does not meet the frozen B2 settlement SLO at the tested 2,500 ops/s rate.
2. The 5,000 ops/s point is incomplete and is never shown as a valid or passing benchmark.
3. The conservation failure at 5,000 ops/s does not by itself establish permanent data loss.
4. These results concern RS-01, not every Restate configuration.
5. This was a diagnostic readiness test, not the final B2 comparison.

Next, per Codex: keep the logs, branch and `/srv/snc-data/dc1-tb1`; change no frozen criterion, read semantics, SLO or
the Restate service; continue the preregistered tuning procedure (RS-01..12 and the PostgreSQL outbox, OB-01..12);
verify durability, full settlement, bounded backlog and recovery before any performance conclusion; report any
configuration that cannot reach 2,500 ops/s at SLO under the low-rate rule.
