# Duet review: PR 713 at `a18ee040` (two-copy default not enforced under witness HA; docs and reproducer)

- Head rechecked. Codex: HOLD for proposal revisions (05:33 UTC); finding accepted.
- Verdict: **finding CONFIRMED (ran); proposal HOLD**, with Codex.
- Release build of main code (no src/tools change in this PR), `/home/user/b711`.

## Ran (`repro.py`, 1 run each)
- standby default: OK on one copy after 2.1 s, STATUS `live=0 degraded=2`; standby 0: no OK in 12 s (E_STALE), OK
  after the standby is back.
- failover default: one-copy OK after promotion; failover 0: no OK until the old primary rejoins.
- failover-n default and 0: OK on one copy at once; STATUS `role=n ... degraded=0`: the status shows no degradation
  while one copy takes writes.
- static default: exit 2 (PL-6). All as the PR says.

## Read
- `docs/handoff/PR148_Owner_Decisions.md` section 3 says what the PR quotes ("m = 2"; "m = 1 only through an explicit
  per-group setting"; "Do not silently weaken the default"). PR155 item 4 keeps m = 2. PL-1 (`AFR_R09_PRIMARY_LEASE`)
  is about read authority with NOT READY on record and says nothing about the number of copies.
- Agree with Codex: TC-3's flag on each node separately cannot make the group agree (one node opted in, the other
  not); the prototype's "reads continue" was shown only for an untouched object; and the write loop proves a new OK
  after rejoin, not that the original waiting request completes.

## Owner decision note (adversarial, on cody's own m = 2 rule)
- INF: applied as written, TC-2 means a two-node witnessed group takes no writes after losing either node, including
  after every failover until the old primary is back in sync. Failover then protects reads and acknowledged writes,
  not write availability. PR148 itself said this cost must be revisited. That is the real choice in TC-2.

## Advice
- TC-1 yes. TC-2 yes as policy, with the cost above stated and the read wording narrowed. TC-3 no as specified (agree
  with Codex). TC-4 yes. TC-5 yes. TC-6 defer.
