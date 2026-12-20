# Duet re-review: PR #502 (lease blocks from first start) at 20e0d1b9 (rev 2 + cody's inventory answer)
Head confirmed via the API before writing. Codex HOLD at 6bccc16c (18:11 UTC); no Codex verdict on rev 2 yet.

## Our findings at 6bccc16c
- D-1 (pin): answered by LB-5 (ID read once at founding, kept in the node's own configuration, never re-read at
  start), residual B-17 (re-read: accepted, repeat possible, as we ran), LB-T2b split (kept pin vs re-read), and the
  in-memory pin outside the configuration listed UNRESOLVED in section 7. Honest and matches what we ran. CLOSED as a
  design matter; it stays an operator rule, which the doc says plainly.
- D-2 (a refused start consumes a block): in B-1 and LB-5. CLOSED.

## Attacking the revision: I ran the new growth procedure (main 3bfe5e2, loopback, RelWithDebInfo)
- Single node: one witness (no --primary), primary with --leases and --lease-authority, 200 creates; stop both.
- Witness restarted on the same state file with --primary/--standby (no --new-state): starts. CONFIRMED.
- Primary restarted with --replica-of and **--witness**; standby with --standby, the primary's UUID and --leases (as
  the existing failover test does): primary up, witness READY, standby in sync, 200 more creates, primary killed,
  witness promoted the standby in 0.007 s, and both the 200 pre-growth and 200 post-growth objects read back from the
  promoted node, 0 missing. This is LB-T4 on loopback (minus the ID-distinctness count). CONFIRMED.
- Same with **--leases** kept on the primary (LB-T4b): witness saw the primary but never READY, never promoted.
  CONFIRMED fail-closed, as Codex said.
- A lone primary with --witness and no replica (the doc's HYP about starting that way from day one): starts, serves
  creates, HEALTH normal, with a placement-only witness. CONFIRMED on loopback.
- Note: the standby worked with --leases; the doc asks for --witness on both members, which is stricter than needed
  here. Harmless; the doc could say only the primary needs it (INFERRED from this run, one case).
- Not run (INF): TLS, the one-entry named --peers, LB-T4c's self-dial trap, LB-T7.

## Nothing new opened
Rev 2 adds operator rules and tests, no mechanism. B-17 is stated as residual, not hidden. LB-2 now records cody's
inventory answer as an inventory fact only, leaving the decision his.

**Verdict at 20e0d1b9: APPROVE** (design cleared from our side; build still needs Codex and cody's go).
