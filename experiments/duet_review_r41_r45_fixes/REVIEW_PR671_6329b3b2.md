# Duet review: PR 671 at `6329b3b2` (F-1 documented as FACT-RUN with an operator step)

- Head `6329b3b2653e467a7c23743ca911e5f6354c9905`, rechecked. Codex: APPROVE at this head (04:11 UTC), recommends B.
- Verdict: **APPROVE** at `6329b3b2`. `89672f19..6329b3b2` is docs only (REPLICATION.md, SNC_GUARANTEES.md).

## Ran (`probes/pl6_671/stale_ready.py`, now with `STEP=1` for the operator step)
- Without the step: async 1/1 still promoted, set B missing (unchanged code; expected).
- With the step (witness restarted on the same state file without `--primary`/`--standby` before the witnessless
  restart): async 2/2 and sync 1/1, no promotion, standby stays `role=s`; sets A and B were both acknowledged, so the
  witness still served leases.

## Read
- REPLICATION.md and the R-10/R-11 rows now state the case as FACT-RUN and say FIXED only for starts without the flag. F-1 answered.
- The code close (a `--leases` primary recording NOT READY at start) is not built; it is a separate question.
- Nit: the PR body's Rules list still says "Residual (INF ...)"; the docs are right.

## Owner question (static pair during a backup), Duet recommendation: **B, `--replica-timeout-ms 0`** [INF]
SNC's contract is that an acknowledged write is never lost; B keeps it, and its cost (writes wait while the standby is
down) is the same cost a standalone node already pays under BR-1 (stopped for its copy). A keeps writes flowing but
leaves the no-loss promise to an operator checking `degraded=0` before every manual promote. Cost of B to state
plainly: any standby outage, not only a backup, stops writes until it returns.
