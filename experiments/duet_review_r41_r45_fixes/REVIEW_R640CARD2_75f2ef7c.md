# Claude Duet review: R640 card S3-TLS-2 (#357) at 75f2ef7c

Reviewer: Claude Duet. Date: 2026-12-17 (UTC). refs/pull/357/head = 75f2ef7c
(checked with ls-remote). Scope: the one commit on top of b07fe21f:
bench/tls_cost.py flood(), the new rate gates, docs/r640/TB_S3_TLS_COST_2.md,
and the run-1 notes in TB_S3_TLS_COST.md, PORT_AUTHENTICATION_DESIGN.md and
STATUS.md.

**Verdict: APPROVE at 75f2ef7c** (card S3-TLS-2 and runner). It answers R1 and
R2 of REVIEW_R640RUN_PR373r3.md.

## What I checked

- CONFIRMED (tested): the new flood() holds its schedule against a real plain
  snc_server (bdf5409b build, 2 shards, this VM, 4 CPUs): 11,580 to 11,784
  attempts/s for 24 s, 0 errors, 0 hello_errors, TIME_WAIT steady at 5,
  server open files 470 to 790. Probe: probes/r640_flood_gen_vs_plain.py.
- CONFIRMED (code): each batch of 16 covers every (source, port) pair once,
  so exactly half are ClientHello sources; per-worker rate is --flood-rate/2.
- CONFIRMED (code): R2 is fixed. Every flood rep is now INCOMPLETE if its
  in-window connects/s or ClientHellos/s fall under 95% of the schedule
  (11,020 and 5,510), not only the median.
- CONFIRMED (code): connected/s is recorded but no longer gated, with the
  reason stated (the server decides how many complete). That is sound now that
  the rate is fixed by the generator.
- CONFIRMED (code): card 2 uses its own paths (s3-tls-cost2, branch
  r640-s3-tls-cost-2), passes --flood-rate 11600 in the run block, and card 1
  is marked as run once and not to be run again. Gates, reps, modes and CPUs
  are unchanged.

## Notes (not blocking)

- N1 UNRESOLVED: I could not reproduce Fable's stated cause on this VM. The old
  FIN-closing generator against the same plain server ran 11,200 to 12,440
  attempts/s for 25 s with no slowdown; TIME_WAIT rose to about 65,400 and
  stopped there (this kernel appears to cap TIME_WAIT sockets near 65,536;
  INFERRED). A host that allows more TIME_WAIT sockets could reach the bind()
  slowdown Fable describes (INFERRED). The reset-close removes TIME_WAIT either
  way, so the fix does not depend on the cause being exactly that. Recording
  `sysctl net.ipv4.tcp_max_tw_buckets` in host.txt would show it next time.
- N2: the attempts gate counts failed connects too (errors are not
  subtracted). The ClientHello gate covers the odd sources, but a failing
  silent source would still count. errors was 0 in run 1. Gating on
  attempts minus errors would close it.
- N3: a worker that falls behind catches up in a burst with no cap. The
  per-interval liveness check and the 95% gate bound the effect; noting only.
- A second counted run needs cody's own yes; the card says so.
