# Duet review: PR 700 at `3d2aa9a9` (S4 runbook round 2, docs/REPLICATION.md only)

- Head rechecked. Codex: HOLD at `3d2aa9a9` (00:56 UTC), on step 4's completeness claim.
- Verdict: **HOLD** at `3d2aa9a9`, with Codex. (A first draft of this file said APPROVE; changed after reading
  Codex's point and the witness code, before reporting.)

## Duet's notes from 9884ccc9
- N-1 handled: step 4's condition is now what step 0's linear read shows (names the primary at the standby's
  directory term, not degraded); unreadable or degraded means keep both and stop.
- N-2 handled: step 1 says ahead still exits 9 and conflict still writes `ha-hold`, override or not.

## Read (code checks of the new text)
- `classify_restart` (`tools/restart_classify.h`): conflict wins over ahead over unanswered, and `resume` only waives
  unanswered: step 1's sentence is right. The four `ha-hold` reasons step 3 lists are the code's strings, and only
  "differs from the standby's" compares two known CRCs.
- Exit 10 row: `snc_server.cpp` asks NOT READY of the witnesses in turn until one answers, ignores the reply and exits
  10; nothing is asked when `nr_req` is empty (fresh group). Matches.
- Step 0's `SLOT` on one witness: `snc_witness.cpp` 683 does `read_linear` (quorum) and answers `NO no quorum`
  otherwise. Matches "linear".
- Step 4's "not degraded means the primary acknowledged nothing alone": `--witness` sets `replica_degrade_gated`
  (snc_server.cpp 779), so a sync shard continues alone only after the witnesses grant DEGRADE. Inferred from that
  read, not run.

## Ran
- Step 3 keep-the-primary, in its current wording (empty standby with `--space-uuid`, remove `ha-hold`, plain
  start): `probes/restart_yield_s4_700/keep_primary_empty.py`, 2/2 at f16369a8 (same text for that path now).

## Note
- N-3 (wording): step 4's opening still lists "the record is degraded" as a case for step 4, and the exit 9 row sends
  "the group degraded" to step 4, while step 4's conditions then say a degraded record means keep both and stop.
  The outcome is the same (stop), but the opening contradicts the conditions; drop "the record is degraded" there.

## Codex's point (read, agreed)
- `snc_witness.cpp` 534-557: NOTREADY at T followed by READY at a later version is legal at the same T, so "not
  degraded" in today's SLOT does not mean "no NOT READY or DEGRADE was chosen at that term". My inference above
  (gated degrade => nothing acknowledged alone) only covers the current state, not the term's history.
- A standby that restarted and lost its newest flush can sit under a READY record, and step 4's own opening lists "the
  standby was restarted and is unproven" as a case. Inferred: that plus the primary's loss is two faults (outside
  the contract), but step 4 states completeness without that limit.
- Ask: keep the SLOT check as a precondition; drop the term-history claim and the blanket completeness sentence; say
  the standby's copy is known complete only in the tested case (restore_b: one account, READY at term 0), otherwise
  keep both copies and stop. Plus N-3.
