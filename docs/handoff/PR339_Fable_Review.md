# Coordinator (Fable) review of PR #339 at 8eca47b

Verdict: APPROVE as a research note. It authorizes nothing, and its labels (DOCUMENTED / PAPER / untested hypotheses) are correct.

Non-blocking notes for any follow-up that turns this into a design:
- N1 Epoch authority. Step 5 needs "a fresh epoch outside the rollback domain" but names no source. Whatever issues it must itself survive an SNC restore (witness/Paxos term or similar); until named, restore fencing is unproven.
- N2 Stuck reservations. Collection waits on a durable ABORTED outcome, so a RESERVED operation whose writer and expiry driver both vanish holds staged bytes forever. A design must say who drives expiry to ABORTED and bound that time.
- N3 Digest agility. Records carry the digest algorithm; a design should say how retained evidence is re-verified or re-digested if an algorithm is retired within the retention period.
- N4 Cost control. The decision rule should keep "store with SNC state" as the default until measurements show a size threshold where separation pays, consistent with KISS.
