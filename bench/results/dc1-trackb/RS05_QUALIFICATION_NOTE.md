# RS-05: one failed positive mark after the freeze (UNRESOLVED)

RS-05 passed its dm-log-writes qualification before the freeze (`qualification/RS-05.json`). After the freeze, PR #222
touched `bench/restate/**`, so `.github/workflows/qualify.yml` re-ran all 36 configurations twice.

## What happened
- FACT (run 47416159548, head 367caa0b, job `restate (RS-05)`): mark m9 failed, all 20 negative controls rejected.
  For 6 probe accounts, the recovered image read before the service started held less than a probe read had returned
  before the mark, e.g. `00000000000000010000000000000f51`: image 1,000,000,021, seen 1,000,000,026
  (`seen_bad 6`, `bad 6`). Every acknowledged write was in the image. Restate's SQL queries just before that read had
  returned "node lookup for partition failed" and been retried.
- FACT (run 47417434769, head ba7773af): RS-05 passed 20 of 20.
- FACT (diagnostic run 47441304469 on the thread branch, not on main): 8 more RS-05 qualifications, 160 positive marks, all
  passed. The diagnostic read the image again 15 s after the check's "settled" read, still before the service ran; in
  all 320 marks (positive and negative) no balance had changed.

## Readings
1. Restate's ingress read returned state that was not yet durable at the mark. That would be a real gap in the probe
   read's durability (the Restate side of `CRITERIA.md`'s settlement probe).
2. The check's pre-service read caught a partition that had not finished replaying, and two equal reads 1 s apart
   passed it as settled. That would be a harness false loss.

The diagnostic did not reproduce the failure (0 of 160), so it supports neither reading: 1 failed mark in 200 so far.
The 15 s re-read rules out slow replay in the runs that passed, not in the run that failed.

## Status
RS-05 is not treated as qualified for any counted run until this is settled, which fails closed under
`CRITERIA.md` ("only configurations that passed ... may be screened or counted"). It may still be screened. The same
read path serves every RS configuration; none of the other 11 has failed a positive mark in three runs.
