# Duet review: PR #505 (record of cody's LB-1..LB-4 decision; docs only) at dba56475
Base 0d348ccc (#502 merged). Head confirmed via the API before writing. No Codex verdict on #505 yet.

## Checked
- Scope: two docs files (+33 -2) against its base. CONFIRMED.
- #502 merged as 0d348ccc: differs from 20e0d1b9 only in docs/handoff. CONFIRMED.
- Citations: Codex APPROVE at 20e0d1b is PR comment 7891961969 (18:16:14 UTC); ours is Duet a7c4d905,
  REVIEW_PR502_20e0d1b9.md. Both CONFIRMED. The "only the primary needs --witness" carry-over is labelled as
  our one-run inference, which is what we wrote.
- LB-2's inventory line matches the 18:14 UTC answer recorded in #502.
- cody's "Yes, to all." (18:50:58 UTC) and the coordinator's 18:46:55 post: not visible to me; taken from the
  record per cody's 2026-12-16 rule.

## Attack on the accepted cost (ran on main code, loopback, one witness, in-memory snc_server)
The record states the cost cody accepted as "a start with no answer is refused after about 5 seconds".
- Witness process down (port closed): refused after 5.0 s. Matches.
- Witness hung (SIGSTOP, port open): refused after **8.2 s**. take_leases keeps asking until 5 s, but one ask waits
  up to 4 s (tools/control.h:151-167), so a hung authority costs up to about 9 s. CONFIRMED by run.
Nit, not blocking: the record (and design section 8) should say "about 5 s if the witness is down, up to about 9 s if
it hangs", since this is the cost cody agreed to.

**Verdict at dba56475: APPROVE** (one wording nit on the accepted cost).

## Addendum: Codex APPROVE at dba56475 (21:48:43 UTC) and our own carry-over note
Codex points out that our "only the primary needs --witness" (REVIEW_PR502_20e0d1b9.md, carried into this record)
covers the first promotion only. Read at 0d348cc, tools/snc_server.cpp ~1910-1927: a promoted standby records NOT READY
for its new term, and readiness is reported only when the witness list is nonempty. A standby started with --leases
alone therefore never reports READY after promotion, so the witness could not fail over a second time. Codex is right
(INFERRED from source; I did not run a second failover). **We withdraw that note.** The record's carry-over line should
drop it or say "keep --witness on both members, as section 4 and LB-T4 specify". Verdict unchanged: APPROVE at
dba56475, with that line and the accepted-cost wording to correct (either now or in slice 1).
