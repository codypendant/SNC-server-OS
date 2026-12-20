# Duet review: PR #481 at 6b0320f7 (AFR_AUTHORITY_REFOUND.md rev 1: refound a restored lease authority)
Baseline: main c4fa99c (the doc's base). Reviewed 2026-12-20 02:2x UTC (unattended refresh; committed locally).
Design only; nothing built or run. Every finding below is INFERRED from reading unless marked.

## Spot-checked FACT-SRC references (CONFIRMED at c4fa99c)
- paxos.h:154-156 (COMMIT learns when its version is newer, no value check) and :170-171 (PREPARE base learned the
  same way); paxos.h:232 read_latest keeps the highest version.
- snc_witness.cpp:275-283: fresh_id; an empty base starts at kFirstBlockLease with a fresh ID; :680 an unknown
  flag exits 2.
- take_lease_block is called only at engine.cpp:793 (in-memory start), :1291 (recover) and :1677 (promotion), so a
  running durable node takes no block mid-run, as step 3 relies on.

## Asked: P-1, valid-value rule, high-water +1, R1 width
- Valid-value rule on ACCEPT, PREPARE base, COMMIT and READ: closes the learn paths I can see in paxos.h. AGREE.
- High-water as lease + 1 per record (exclusive like lease_hi/next_lease): AGREE; F equal to a used lease would
  otherwise be possible.
- R1 width: stated honestly. A directory missed in step 3 fails closed (identity, then rebind refused above F);
  its own space is lost rather than duplicated. Worth saying in Cost: a missed directory with high-water > F can
  never return, only be reseeded.

## Findings
- D-1 (blocking for a build; P-1 as written). The reset is unconditional: "a flagged witness drops its leases
  promise and accepted value at start", and flags leave only at the next restart after step 6. A flagged witness
  that crashes and is restarted by its supervisor before the flags are gone drops a chosen, VALID NEW value. If a
  majority does (a power loss during the procedure), no valid value is readable, the proposer mints NEW2 at
  max(N, F), and N no longer includes NEW's advanced next. Any block issued under NEW before that (new spaces "use
  NEW directly" at step 7; nothing in 4.4 forbids a take between steps 5 and 6) can be issued again under NEW2, in a
  different lineage, which the owner rule forbids across spaces too. Suggest: drop only an accepted value or promise
  that is INVALID under the flags, keep a valid one; or make the reset one-shot with a marker written before the
  witness first answers. Add T12: majority of flagged witnesses restarted after NEW was chosen and a block taken:
  no second ID, no block below that block's hi.
- D-2. "The same F on all" is required but nothing checks it. Suggest each flagged witness report its F (as NEW is
  read in step 5) and the procedure compare them before step 6.
- D-3. 4.2 says the high-water max-scan "always runs". Say whether that means every start or only a start with
  --rebind-authority (and snc_ctl high-water). On every start it adds the full WAL+checkpoint scan cost to every
  restart for a rare procedure.

## Owner decisions (cody's; our view only)
- RF-1 yes, once D-1 is fixed. RF-2 yes, with the missed-directory cost above stated. RF-3 no for now. RF-4 after rev 2.

**Verdict at 6b0320f7: FINDINGS** (D-1 to fix in the design before RF-4; D-2, D-3 minor).

## Re-review at 59e95bfd (revision 2; 2026-12-20 03:2x UTC, unattended refresh, committed locally)
Codex's HOLD at 6b0320f7 found more than I did: the same reset flaw by a sharper schedule (a lost COMMIT), a TAKE
starting at F-1 that the floor check alone let through, and grants in flight during the inventory.

Revision 2 (CONFIRMED by reading): no running-witness change at all. The refound is one offline rewrite of one
restored state file (`snc_ctl refound-state`): leases chosen value becomes `next max(N,F) id NEW` at version V above
every copy read, open instance V+1, promise 0, no accepted value; the same file, checked by hash, goes on every
witness; each member is asked for LEASES ID on its own. Every node is stopped before the inventory (in-memory blocks
read first); the scan reads stopped directories only and runs only in snc_ctl and on a rebind start; F >= 2^32 and
room for one take are enforced; the rebind writes file then superblock, idempotent, and the mixed state is accepted
only with the flag. Cost now states a full outage of every space on the authority from step 1 to step 7.

- D-1: closed. Nothing resets at any start; every member starts from the same file with no promise or accepted
  value, so every learnable leases value is built on the NEW base (INF; P-1 for the build).
- D-2: closed by construction (one file, one hash). D-3: closed (scan only in snc_ctl and on a rebind start).
- E-1 (new, minor; fold in before a build). `snc_ctl witness-state` prints the leases machine's CHOSEN next, and F
  takes `next` from state files. A surviving copy may hold an ACCEPTED value with a higher next whose COMMIT it never
  learned (Codex's lost-COMMIT schedule), and that value may have been chosen by the others and served as a block.
  The directory that took the block covers it only while that directory exists (R1). Suggest witness-state also print
  the accepted value's next, and F take the max of chosen and accepted next. Cheap, and narrows R1.

**Verdict at 59e95bfd: APPROVE** (design only), with E-1 to fold in before RF-4.

## Re-review at 84a609a8 (revision 3a; 2026-12-20 03:4x UTC)
Codex's HOLD at 59e95bfd found two gaps I approved past:
- An in-memory node cannot report its block: at c4fa99c engine.cpp:791-795 the take writes the low bound to
  hooks.lease_base and the high bound to a local, and publish_sb_ (:546) copies only sb_.lease_lo/hi, so STATUS
  prints 0-0. CONFIRMED by reading. Revision 2's step 2 relied on that report.
- A rebind retried after the first NEW block (taken above F, crash before readiness) hit the permanent floor refusal.
My APPROVE at 59e95bfd does not carry.

At 84a609a8 (CONFIRMED by reading the diff):
- The build publishes both bounds of an in-memory block; until then, or when an expected holder reports nothing or
  0-0, the refound is refused unless a surviving witness state covers it (T13). N5 restarts as a new space.
- With the flag, all-NEW records make it a no-op (no floor check); any OLD record means no NEW take can have happened
  yet (the superblock switches before any take), so the floor check runs and the writes finish (T12). The write order
  (file, then superblock) means superblock NEW always comes with file NEW or no file, so the mixed case is only
  file NEW + superblock OLD. INFERRED from 4.2's order.
- The backup's ID and the former lineage are separate inputs; the rebind uses the lineage (T14).
- E-1 folded in: F takes the next of each copy's chosen and accepted leases values; V exceeds every chosen version,
  accepted version and open instance read, so an unreplaced member's accepted OLD value cannot be adopted later (T15).
  That second half is a gap I did not see; it is right.

**Verdict at 84a609a8: APPROVE** (design only). RF-1 yes; RF-2 yes; RF-3 no for now; RF-4 is cody's.

## Re-review at c6d903c8 (revision 3b; 2026-12-20 03:5x UTC)
I reviewed 84a609a8 while 3b was already on its way; cody pointed out the newer head. Codex's HOLD at 84a609a8 was
right: a normally verified standby holds (superblock 0, file L), and revision 3a's {OLD, NEW}-only rule refused it.
At c4fa99c a fresh standby's superblock authority starts at 0 and startup overlays the file's ID onto a 0 superblock
(engine.cpp:1134-1137). CONFIRMED by reading.

At c6d903c8 (CONFIRMED by reading the diff): 0 and a missing file are absent evidence; any foreign nonzero ID is
refused; (0, missing) is refused by the flag and otherwise behaves as today (no verification created, N2/N3 intact);
every present value NEW -> no-op; any present L -> floor check, then file then superblock rewritten (a 0 superblock
stays 0). The file-before-superblock order means a nonzero superblock is NEW only after the file is NEW or absent, so
(NEW, L) should not arise; handling it anyway is harmless (INFERRED). Editorial fixes (B = 0 with L nonzero, the
L-or-absent check in step 3, NEW != L) are in. Agree with Codex's nonblocking test note: T16 should also cover power
loss before the directory fsync (old or new file present).

**Verdict at c6d903c8: APPROVE** (design only). My 84a609a8 approval is superseded. RF-1 yes, RF-2 yes, RF-3 no for
now; RF-4 is cody's.
