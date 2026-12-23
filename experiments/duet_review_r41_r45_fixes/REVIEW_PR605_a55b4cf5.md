# Duet re-review: PR 605 rev 3 (AFR-R-09 primary lease design, PROPOSED, docs only)

- Head: `a55b4cf500e7dc005b2db4ebe1e023a7ba5d3e22` (rev 3: `b3658631` answers Codex's re-review HOLD at `121f30f3`; `a55b4cf5` folds our N-1 to N-3). Head rechecked just before writing.
- Verdict: **APPROVE** at `a55b4cf5`, as a PROPOSED design for cody's decisions. It authorizes no code.
- Codex: HOLD at `121f30f3` (17:13 UTC). **No Codex verdict yet at `a55b4cf5`.**
- We missed Codex's `121f30f3` point in our own APPROVE there: we checked mixed builds only against the rev 1 split-build gap, not against a READY pair whose old primary is stopped during the cutover. Codex is right; rev 3 fixes it.

## What changed (read, docs only)

- 5.6 cutover: stop the old standby, then the old primary; start both on the new build; a promotion decided in between is a normal failover between new-build nodes, and the cutover resumes from the witnesses' term and roles.
- S1 test: a previously READY pair, primary restarted past `failover_ms`; no overlapping service; roles match the witnesses; "no promotion" asserted only while NOT READY is confirmed.
- 5.4: `alone_ok` is term-tagged, atomic, cleared with a release store before READY (our N-1, N-2).
- S1: the B2 ctest is required, since `stale_reads.py none` cannot reach B2 (our N-3).
- Section 11: the cutover is an operator rule; the nodes do not enforce it.

## Attacks on the new cutover (INFERRED from the design and the witness code at `31d144bd`)

| Order of events | Outcome |
|---|---|
| Standby stopped, primary keeps running past `replica_timeout_ms` | The primary asks DEGRADE; the group is NOT READY; the witnesses cannot promote (`snc_witness.cpp:1085`). The new standby rejoins and catches up. Safe |
| Both stopped quickly, group still READY; new standby started first; old primary gone past `failover_ms` | Promotion of a new-build node, start wait applies. Rev 3's step 3. Safe |
| Primary stopped first (against the procedure) | The witnesses may promote the **old-build** standby, which serves ungated until it is stopped. Rev 3's order avoids this; the doc should say why the standby goes first |

The order "standby first" matters: it is what keeps an old-build node from ever being promoted. That reason is not written down.

## Notes (nonblocking)

- N-1: state in 5.6 why the standby is stopped first (above), so an operator does not swap the order.
- N-2: the cutover is unenforced (section 11 says so). One cheap partial guard for S1 to consider: a new-build primary whose standby handshake is refused for version asks NOTREADY at once, so a new primary next to an old standby always makes the group NOT READY. The reverse direction (old primary, new standby) cannot be guarded without changing the old build.

## Limits

- Design review only; nothing built or run for rev 3. The reproduction from our `121f30f3` review stands.
