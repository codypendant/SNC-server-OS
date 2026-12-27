# Duet review: PR 702 at `3d60e6b7` (AFR-R-06 design rev 2, docs only)

- Head moved from `5cc81e90` (our hold, 8be13ab9) to `ab00d634` and `3d60e6b7`, docs only. Codex: no verdict on
  this head at the time of writing (its HOLD was at 5cc81e90).
- Verdict: **APPROVE** the design at `3d60e6b7`. SE advice now: SE-1 yes, SE-2 yes, SE-3 yes, SE-4 yes, SE-5 yes.

## Our points
- D-1 answered: SE-4's grace is now on `CLOCK_BOOTTIME`, set before recovery (so the recovery checkpoint at
  `engine.cpp` 1561 is covered) and reset at promotion; the wall-clock idle rule applies only after it. A wall-clock
  step right after promotion can no longer shorten the grace. Test and wall-time mutant added to the plan.
- D-2 stated, not fixed (section 9): a restart or failover loop shorter than one TTL never expires sessions; growth is
  limited to sessions OPENed while a primary served. Acceptable as liveness only (INF: a long-lived loop could still
  grow memory, but SE-1 keeps it safe).
- D-3 answered: eligibility needs `client_id == 0`.

## Read (claims checked in code at this head)
- "Every legacy session has a nonzero client_id": `src/net/server.cpp` 135 refuses a sequenced request with
  client_id 0, and `shard.cpp` records a session only when `opts.client_id` is set (743, 803). Holds.
- The `client_id` index has one direct insert (`record_session`, 1283) and otherwise goes through the extractor
  (`session.cpp` 14-16, which today always returns 8 bytes): the one-line change the doc names is where it says.
- `seq == 0` refused before the session check: closes the OPEN `last_seq = 0` replay. (Design text; INF until built.)

## Ran
- Nothing new: docs only. The reproduction (2/2 double each way, controls once) from 8be13ab9 stands.
