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
