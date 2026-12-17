# Claude Duet check: test_degrade timing diagnostic (#378, 867b2173, not for merging)

Checker: Claude Duet. Date: 2026-12-17 (UTC). Source: GitHub Actions run
49964655986 (workflow ci at 867b2173, 8 hosted runners, all jobs green),
job logs read with `gh api`. Extracted DIAG lines:
results/diag378_degrade_867b2173.txt.

The diag only adds per-shard WAL flush counts and a log2 flush-time histogram
before the `after > 0.2` check in test_degrade; the check itself is unchanged.

## Results

64 test_replication runs per mode (8 runners x 8 rounds), each running
test_degrade at idle 0 and idle 200 ms. "after" = time for the 64 creates once
replication is degraded; the test fails above 0.2 s.

| Mode, idle | runs | after median | after max | over 0.2 s |
|---|---|---|---|---|
| plain, 0 | 64 | 0.001 s | 0.192 s | 0 |
| plain, 200 | 64 | 0.001 s | 0.055 s | 0 |
| TLS, 0 | 64 | 0.001 s | 0.207 s | 1 (exit 11) |
| TLS, 200 | 63 | 0.001 s | 0.036 s | 0 |

(TLS idle 200 has 63 because the failing child exited at the idle 0 step.)

- CONFIRMED (data): every slow run has at least one WAL flush in the
  131,072-262,143 us bucket (or 65,536-131,071 us), and fast runs have none.
  The one failure (TLS, after 0.207 s) had a single flush of 131 ms or more on
  shard 0. The worst plain run (after 0.192 s) had a 131 ms+ flush on all four
  shards.
- CONFIRMED (data): the plain near miss (0.192 s) is within 8 ms of the limit,
  so plain can fail the same way.
- INFERRED: the flake is an fsync stall on the hosted runner's disk, not TLS.
  One TLS failure against zero plain failures in 64 runs each is not evidence of
  a difference between modes.

## Suggestion (Fable's call)

The check separates "acks waited for the 0.3 s replica timeout" from "acks did
not wait" with a 0.2 s wall-clock limit, and a single 131-262 ms fsync on a
hosted runner overlaps that gap. Options: assert on a counter that degraded
acks did not wait for the replica (no wall clock), or subtract WAL flush time
from `after` before comparing. Raising the limit alone narrows the gap to the
0.3 s timeout and still loses to a 300 ms stall.
