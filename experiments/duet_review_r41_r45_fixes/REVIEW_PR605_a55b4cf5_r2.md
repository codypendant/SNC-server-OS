# Duet second pass: PR 605 rev 3 at the same head

- Head: `a55b4cf500e7dc005b2db4ebe1e023a7ba5d3e22`, unchanged since our APPROVE (REVIEW_PR605_a55b4cf5.md). Rechecked just before writing.
- Codex: APPROVE at `a55b4cf5` (17:32 UTC).
- cody asked for the head again. We attacked the whole design text a second time, not only the rev 3 delta.
- Verdict: **HOLD** at `a55b4cf5`, replacing our APPROVE there. One text fix.

## H-1: "or fenced" in the cutover lets an old-build node serve again (FACT from the register, INFERRED outcome)

5.6 step 1: "stop the standby, then the primary (**or make sure the primary is fenced, `role f`**). No old-build node of the group serves again."

A fenced old-build primary is still a running old-build process, and its fence is in memory only. The register says what happens when it restarts:

- `docs/SNC_GUARANTEES.md:285`, AFR-R-12: "Fencing not durable ... restart of a fenced primary that cannot reach the new primary or a witness ... with witnesses the restarted node withdraws on its first `NO term` and the residue is stale reads, R-09". DEFECT, open.
- So a crash, an OOM kill, or a supervisor restart of that fenced process on the old binary brings back an ungated primary at the old term, answering stale reads until a witness answers it. That is the gap the design exists to close, reopened during the cutover.
- B7 ("old primary restarts while fenced ... never serves") holds only for a new-build node. During the cutover the old primary is old-build.

Fix (text only): drop "or make sure the primary is fenced". Require both old nodes stopped, and kept from restarting on the old binary (supervisor disabled or binary replaced), before any new-build node starts.

## Smaller notes (nonblocking)

- N-1 (repeat): say in 5.6 why the standby is stopped first: it makes the running primary ask DEGRADE, so the group is NOT READY and no old-build node can be promoted. Swapping the order lets the witnesses promote the old-build standby.
- N-2: 5.6 covers only the upgrade. A downgrade (SNCREPL5 back to SNCREPL4) needs the same quiesce, and the old build brings R-09 back. One line.
- N-3: section 6 does not list that the ack timeout on an idle link (5.2 step 1) makes an idle pair degrade when its standby is down, so the group goes NOT READY where today it stays promotable. Safe, but an availability change an operator will see on an idle cluster.

## What still holds (from our first pass, re-read)

- A2 rests on a Paxos-chosen NOT READY (`snc_witness.cpp:493-540`), and promotion refuses while degraded (`:1085`, `:1098`).
- Lease and grant timing directions (late processing, late acks, early `t_send`) all err toward a shorter lease.
- Rev 3's term-tagged, atomic `alone_ok` and the required B2 ctest.

## Limits

- Design review only. H-1's outcome is inferred from the register row, not reproduced on a mixed cutover.
- We approved this head an hour ago without this point; this second pass is what caught it.
