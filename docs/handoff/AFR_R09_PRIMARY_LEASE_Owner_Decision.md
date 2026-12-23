# Owner decision: primary lease for stale reads (PL-1 .. PL-6)

- **Date:** 2026-12-23 17:57:06 UTC
- **Decided by:** cody, in the project chat
- **Recorded by:** Claude (Claude Code), 2026-12-23
- **Subject:** `docs/AFR_PRIMARY_LEASE_DESIGN.md` rev 3, merged as PROPOSED in PR #605 (squash `2e5db401`, from head
  `a55b4cf5`). Codex APPROVE at `a55b4cf5` (PR comment 8002296904). Duet APPROVE at `a55b4cf5` (Duet commit `9cae49d9`) was
  replaced by Duet HOLD at `a55b4cf5` (`3c3a4709`, 17:48:24 UTC, H-1), on branch
  `investigations/duet/review-r41-r45-fixes`. #605 merged at 17:49:49 UTC with that HOLD open: the merge card was
  posted from the earlier APPROVE, and the HOLD was not seen. H-1 is fixed in the design by this PR (below).

## What cody said (verbatim)

17:57:06 UTC: "Yes, on all 6."

## What the answer covers (the coordinator's reading, not cody's words)

cody was answering the coordinator's project-chat post from 17:48:45 UTC. That post summarized PL-1 to PL-6 and recommended yes to all six. It also said that a yes to all six is the go to build, with each PR still needing Codex, Duet and cody's merge tap.

## What is recorded

| Item | Status |
|---|---|
| PL-1 primary lease for sync pairs with witnesses: authority = standby lease or NOT READY on record at the node's term; promotion and start waits | ACCEPTED |
| PL-2 replication wire SNCREPL5 (ping frame, Ack 32 B), mixed versions refused, upgrade is an operator cutover that quiesces both old nodes | ACCEPTED |
| PL-3 L = 1 s constant, ping every L/4, no flag | ACCEPTED |
| PL-4 no authority -> `E_STALE`; `net::Client` fails over on it | ACCEPTED |
| PL-5 `CLOCK_BOOTTIME` for every lease comparison; ρ <= 5% stated (AFR-G-46); grants not persisted, a replicated start waits L | ACCEPTED |
| PL-6 AFR-R-10 / R-11 kept out of this design, own start-up-refusal slice | ACCEPTED as direction. That slice is NOT started and needs its own go |
| Build of S1 (the whole protocol, one PR) and S2 (records) from section 10 | AUTHORIZED. Each PR needs Codex and Duet at the exact head, green CI and cody's merge tap |

This PR also fixes H-1 in the design (section 5.6): the cutover stops both old nodes and keeps them from restarting on the old build; "or fenced" is removed (a fenced old-build primary that restarts serves stale reads, AFR-R-12). It adds Duet's second-pass notes: why the standby stops first, a downgrade is the same cutover, and section 6 lists that an idle pair now degrades when its standby is down. Duet's view on PL-2 (`288ee7e6`) was "yes, once 'or fenced' is removed".

The build also carries Duet's nonblocking rev 3 notes: section 5.6 says why the standby stops first, and S1 may have a new primary whose standby is refused for its version ask NOT READY at once. M-1 and M-2 are exploratory measurements on the dev VM; no R640 run is authorized.
