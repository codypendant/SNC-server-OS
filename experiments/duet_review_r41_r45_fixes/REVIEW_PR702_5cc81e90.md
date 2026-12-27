# Duet review: PR 702 at `5cc81e90` (AFR-R-06 session expiry double apply: evidence + proposed design, docs only)

- Head rechecked. Codex: HOLD on the design at `5cc81e90` (02:06 UTC), finding accepted.
- Verdict: **finding CONFIRMED (ran); design HOLD**, with Codex, on SE-4 as written.
- Code at this head equals the 8789a4a2 build (no src/include/tools change), so that build was used.

## Ran
- `session_expiry.py step 7200 2 double`: 2/2 double (balance 1000 -> 1200, resend after expiry not replayed).
- `step 0 1 once`: replayed, 1000 -> 1100. `skew 7200 2 double`: 2/2 double after failover to the skewed standby.
  `skew 0 1 once`: replayed. Matches the PR's table.

## Read
- `shard.cpp` 1263-1290: `record_session` creates a session when none is found, so "never had one" and "had one,
  deleted" are the same state, as the doc says. `engine.cpp` 1802-1807: primary-only expiry by `::time()` at
  checkpoint; 1561-1564: the recovery checkpoint (remap, orphans, fresh, hole) also runs it.
- SE-2's "ObjectIDs never reused": every start as primary (`engine.cpp` 1267-1276) and every promotion (1700) takes a
  fresh lease block before minting, so an OPEN lost in an async failover cannot be re-minted for another client.
  Sessions are runtime objects (`moves_with_slot`: type < 256) and stay on their shard across slot moves (3790).

## Design points
- D-1 (agrees with Codex 1): SE-4 uses `max(touched_s, serving_since_s) + ttl < now_s`, all wall clock, so a forward
  step right after promotion defeats it. The grace must be on an elapsed clock and set before any expiry pass,
  including the recovery checkpoint at start (`engine.cpp` 1561), which runs before the node serves. (Read/INF.)
- D-2 (new, INF): a grace that restarts at every process start means a primary in a crash or restart loop never
  expires sessions. Liveness/memory only, but say it and bound it (or count grace from first serve since the
  record's last READY, not from each start).
- D-3 (agrees with Codex 2): a legacy `System.Session` already has an ObjectID; a lookup by ID with only type and
  deleted checks would accept it. Needs an explicit OPEN-issued marker.

## SE items (advisory)
- SE-1 yes. SE-2 yes, with the OPEN-only eligibility marker. SE-3 yes. SE-4 not as written: yes to an elapsed-clock
  grace set before any expiry pass, with D-2 stated. SE-5 yes.
