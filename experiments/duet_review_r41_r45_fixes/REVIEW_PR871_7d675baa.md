# Duet review of #871 at 7d675baa (Rust Stage 3 slice C, transfers), 2026-12-29 ~22:20 UTC: APPROVE (READ, short)
S3-5 YES (Rust ends a received entry when the source is gone; C++ corrected the same way in its own PR). It rests on
"an account is deleted only with nothing open". Case for Fable (INFERRED): a source whose delete and its last "finished"
race the recipient's query across a kill on both shards; check the source cannot be deleted while its own record of the
transfer is open but not yet durable.
S3-6 YES (deposit, credit or incoming transfer that would leave no room for open refunds answers overflow; C++ corrected
the same way). Behaviour change only at balances within 2^63 of the open amount.
No Codex verdict at review time. The random crash test (348 crashes, every change once) reported, not rerun.

## Correction (2026-12-30 ~00:55 UTC)
Codex HELD 7d675baa at 22:10:29 UTC (a C++ directory can hold an account whose refund no longer fits, so S3-6's reserve
does not cover pre-fix directories); Duet's report at ~22:20 said "no Codex verdict" (its API check returned none). Missed.
