# Duet review: PR #490 (refound slice 2: in-memory block in HEALTH/STATUS, snc_ctl high-water) at f156d9b2
Baseline: main c9475a44 (#488 merged; verified it carries 6a3a1a80's change outside docs). Head confirmed via the API
before writing. CI at f156d9b2: green (fast tests, TLS process tests, dm-log-writes, differential; full suite skipped).
Written in an unattended refresh: committed locally, not pushed.

## Checked (CONFIRMED unless labelled)
- `lease_high_water` is the N2 scan moved out of `refuse_held_block`, plus the superblock maximum and `+1` per record.
  N2's decision is unchanged in effect: `||` short-circuits, so the scan runs only when the superblock fields alone
  don't already refuse, as before; and with lease_hi 0 and next_lease < 2^32, `hw >= 2^32` iff some record lease is
  >= 2^32.
- In-memory nodes now set `sb_.lease_lo`/`lease_hi` after `take_lease_block` (which checks against the old values
  first). Other readers of lease_hi in engine.cpp are the durable start path, checkpoint and promotion; none changes
  meaning for an in-memory node (INFERRED from reading those call sites).
- `snc_ctl high-water` prints both authority records and the high-water; exit 1 on no superblock or a damaged
  authority file.
- Tests at f156d9b2: test_refound_state.py 11 of 11 scenarios, test_lease_authority OK.

## Our two #488 test gaps
Both now closed: the mutants that survived at 6a3a1a80 (drop the "by" keyword check; accept 5-token bodies) are
caught by the three bodies added in f156d9b2.

## Mutants (11)
Caught (9): the two #488 gap mutants; in-memory lease_hi or lease_lo not set; high-water without +1; checkpoint
scan skipped; scan from LSN 1 (false fatal, as in #465); superblock lease_hi left out; damaged file exit 0.
Survived (2):
- **Leaving `next_lease` out of the high-water** (finding, test gap). A standby raises next_lease to what it has
  installed (engine.cpp ~1834) and, once its checkpoint drops deleted objects' records, only next_lease remembers
  those IDs (the design's own words, section R2 line ~256). No test runs high-water on such a directory, so a later
  change that drops next_lease would go unnoticed. The code is right as written. Suggest one n2-style case: a standby
  that installed IDs, deleted them, checkpointed with its segments reclaimed, then `lease_high_water == next_lease`.
- Counting counter-mode leases (< 2^32) in the high-water: INFERRED equivalent (F >= 2^32 anyway; a counter can't
  reach 2^32 - 1 before kCounterSpent).

**Verdict at f156d9b2: APPROVE** (one test-gap note above, not blocking).
