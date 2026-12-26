# Duet reviews: PR 688 (merged), PR 689 at `e40fd16c` (AFR-R-56 S1: standby proof frame, SNCREPL6)

## 688
- Unchanged since Duet's APPROVE at `ab43ac4a`; merged 13:52:38 UTC.

## 689 at `e40fd16c`: FINDINGS (one test gap; the code itself read correct)
Head rechecked. Codex: APPROVE S1 at `e40fd16c` (13:54 UTC), with test notes for S2.

Build-go record: cody "Yes on all." at 12:39:52 UTC, replying to the coordinator's post of 12:38:06 UTC that put
BP-1..BP-4; checked against the SNC OS chat, verbatim.

Ran (`test_proven.py`, Release build of the head):
- 2/2 pass (p1, p3, p4, p5), 13 s each.
- Duet p6 (`probes/proven_689/duet_p6.py`): after a failover, the old primary rejoins (`--rejoin`, reseeded) as
  standby of the promoted node and reports `role=s term=1 proven=1`. So the term check in the receiver does not block
  proof after a failover (the reseeded standby takes term 1). Worth adding to the suite.
- Mutants:
  - predicate replaced by "sync and link live" (no catch-up or ack checks): caught (p-tests fail).
  - **M-a, receiver ignores the frame's term: survives.**
  - **M-b, receiver ignores term and the `first_lsn <= durable_lsn` check: survives.**
  - **M-d, `Shard::promote` no longer clears `proven_`: survives** (STATUS only reports proof for a standby).
- F-1: the receiver's two guards (term, durable LSN) have no test that fails without them. Once S2 lets proof gate
  promotion, they are what stops a proof from another term or ahead of the standby's own durable log. Add a
  test that sends a proof frame at the wrong term, and one ahead of the standby's durable LSN (a test hook on the
  sender, or a crafted frame on a link as p5 does for Hello), each leaving `proven=0`. M-d is minor today; it matters
  only if a node can return to standby within one process.

Read: the predicate is the existing readiness predicate factored out (`sync_ready()`), sent once each time it starts
to hold, reset on link close; proof kept in memory, zero at start, kept across link loss; STATUS needs every shard.
