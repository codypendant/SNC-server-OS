# B2 result: PostgreSQL outbox OB-02 on the R640

Card `docs/r640/TB_B2.md` rev 5 (authorized by cody 2026-12-05 22:10 UTC), one session 2026-12-06 01:43 to 02:00
UTC at 5d760be. Evidence: branch `r640-dc1-b2-outbox` (ed5d486), `bench/results/dc1-trackb/b2-r640-outbox/`.

## Result: capacity UNRESOLVED; recovery not comparable
```
bisect 2500 ops/s 120 s: pass  rc 0  probed 603 misses 5
bisect 5000 ops/s 120 s: pass  rc 0  probed 1216 misses 12
bisect 10000 ops/s 120 s: invalid (harness: exit 1; conservation check failed)  rc 1  probed 2476 misses 1529
bisect 10000 ops/s 120 s: fail (misses 26 > 24)  rc 0  probed 2476 misses 26
bisect 7071 ops/s 120 s: invalid (harness: exit 1; conservation check failed)  rc 1  probed 1745 misses 1131
bisect 7071 ops/s 120 s: invalid (harness: exit 1; conservation check failed)  rc 1  probed 1745 misses 1124
DONE capacity UNRESOLVED ops/s: UNRESOLVED: the bisection step at 7071 ops/s was invalid twice; recovery not run: no capacity was measured, so 80% of it is undefined (not comparable)
```
Per the frozen rules (a failed conservation check makes a run invalid; a bisection step invalid twice is
UNRESOLVED) the capacity is UNRESOLVED, between 5,000 (passed) and 10,000 (failed). Per I1 there is no recovery run.

## The conservation failures (three runs)
| Run | rate | completed | deficit (sum short) | mismatched accounts | in doubt | probe misses | end of server log |
|---|---|---|---|---|---|---|---|
| run003 | 10,000 | 1,199,998 | 720,005 | 512,770 | 0 | 1,529 of 2,476 | workers inside the outbox `DELETE` |
| run005 | 7,071 | 848,519 | 530,274 | 410,908 | 0 | 1,131 of 1,745 | workers inside the outbox `DELETE` |
| run006 | 7,071 | 848,519 | 532,146 | 412,024 | 0 | 1,124 of 1,745 | workers inside the outbox `DELETE` |
| run004 (ok) | 10,000 | 1,199,998 | 0 | 0 | 0 | 26 of 2,476 | workers idle in `pg_sleep` |

- FACT: every failure is a deficit (balances sum below expected), never a surplus; 0 in doubt; 0 errors, 0
  rejections, drained, no backlog at the client.
- FACT: the mismatch counts are what that many missing unit credits spread uniformly over 1,001,024 accounts give:
  1,001,024 x (1 - e^(-720,005/1,001,024)) = about 513,400 (seen 512,770); run005 about 411,700 (seen 410,908); run006 about 412,800 (seen 412,024).
- FACT: in the failed runs the outbox workers were still applying credits when the server stopped; in the passing
  runs they were idle. The probe misses (61 to 65%) show credits settling far behind in the same runs.
- INF (most likely): the missing money is credits still queued in the outbox when the conservation check ran, not
  lost or duplicated money: the workers fell behind and did not catch up (the same run passes or collapses at 10,000
  ops/s, a cliff rather than a gradual limit).
- UNRESOLVED: the check declares the state settled after two equal scans, yet the workers were still applying
  credits; equal scans need no credit committed during a whole scan, so the workers were then very slow or stalled.
  Why is not in the evidence. Loss is not excluded by this evidence.
- Next, read-only (Codex 2026-12-06, Session A): each run's PostgreSQL data directory is kept under
  `/srv/snc-data/dc1-b2-outbox/run00N-*/mnt/pg`. On a copy, `sum(balance) + sum(amt) FROM outbox` equal to
  1,001,024 x 10^12 supports net conservation only; it does not by itself prove that no individual credit was lost
  or duplicated (a loss and a duplication can cancel). Any other total is a real loss or duplication. Per-account
  reconciliation against the retained ack log decides individual credits. Nothing here can turn a run into a PASS.
- Session A result (2026-12-06, `B2_OUTBOX_FORENSIC.md`): runs 003, 005 and 006 are explained by queued credits
  (every account reconciles, 0 short, 0 over); run004 had nothing queued. Why the workers stopped stays UNRESOLVED.
  The capacity above is unchanged.

## Validity checks
- FACT: identity passed: commit 5d760be, `dirty` false, PostgreSQL 18.7, config OB-02 with its effective settings.
- FACT: host 72 CPUs `performance`, `numa_balancing 0`; idle baseline 0 queued, 0 flush or FUA.

## Deviation
- Step 2 was run by the R640 Claude through a passwordless `sudo` rule, at cody's instruction, not by cody in his own
  terminal as card rev 5 says. It ran the same `root_prep.sh`, whose output (host record above) shows the required
  settings. Codex (2026-12-06): it does not by itself invalidate the evidence. cody decided on 2026-12-06 at 02:45 UTC
  that the R640 install is a throwaway test host and full root there is acceptable; later cards let the R640 Claude
  run the root step (`docs/r640/README.md`).
