# Claude Duet check: R640 S3-TLS-2 run (fb92b743) and its record (#357 b245458b)

Checker: Claude Duet. Date: 2026-12-17 (UTC). Read from branch
r640-s3-tls-cost-2 at fb92b743 (tls_cost.json) and refs/pull/357/head =
b245458b (ls-remote).

**Result: the PASS stands.** The record at b245458b matches the data.

- CONFIRMED (data): run at env.head 75f2ef7c, the card I approved;
  --flood-rate 11600; 28 of 28 reps, no INCOMPLETE reason; VERDICT
  tls PASS, tls+flood PASS.
- CONFIRMED (data): G1 0.987x throughput (36,883 vs 37,370), 1.016x p99
  (516,096 vs 507,904 ns). G2 0.948x (35,159 vs 37,072), 1.016x p99
  (524,288 vs 516,096 ns). Every flood rep held 11,600 attempts/s and 5,800
  ClientHellos/s in the window, 0 errors; completed connections about 11,580/s
  plain and 7,480/s TLS.
- CONFIRMED (data): p99 is reported in 8,192 ns buckets, so each p99 ratio is
  one bucket step (about 1.6%), well inside the 1.10x limit.

## What the samples add (not in the record)

Computed from the per-thread CPU ticks in the 0.5 s placement samples, first
to last sample in each measured window (USER_HZ 100 assumed, INFERRED):

| Mode | shard on CPU 2 | shard on CPU 4 | snc-tls |
|---|---|---|---|
| plain, tls, plain+flood | 82-84% | 82-83% | idle |
| tls+flood, all 7 reps | 84% | 83% | **100% on CPU 10** |

- C1 CONFIRMED (data): under the flood the handshake thread is saturated on its
  own core in every TLS+flood rep, and about 36% of flood connections do not
  complete (7,480 of 11,600/s). G2 therefore measures established-client cost
  while the handshake path is saturated but isolated on a dedicated core.
- C2 INFERRED: on a host where snc-tls shares a CPU with a shard, the flood
  would compete with request handling, and this result does not cover that
  placement. The card's frozen CPU layout is what was approved; this is a scope
  note, not a finding against the run.
- C3 INFERRED: a new client connecting during the flood waits on a saturated
  handshake thread. That is admission, which the record already says G2 does
  not cover (the 64+ source limit stands).
