# Duet re-review: PR 609 at `24d10b1e`

- Head: `24d10b1e80999f096254052fa097c282a549fb66`. Head rechecked just before writing.
- Codex: APPROVE at `ea54fc9e` (18:41 UTC); no verdict at `24d10b1e`.
- Verdict: **APPROVE** at `24d10b1e`.

## What changed (read)

- `c7647b4a` (our F-3): step 1 now disables restarts for both nodes, stops the standby, then the primary, and replaces the binaries only after both are down.
- `24d10b1e` (Codex note): step 3 says a quick stop can leave READY on record, so a promotion during the cutover is a normal failover.

## Attacks (INFERRED)

- Both stopped quickly, READY still on record, new standby started first: the witnesses may promote it; it is new-build and passes the start wait. The old primary cannot restart (restarts disabled). Safe.
- Standby stopped, primary left running: it degrades; the group is NOT READY; nothing is promoted. Safe.
- Mixed pair: cannot form, since no node restarts until both binaries are replaced.
