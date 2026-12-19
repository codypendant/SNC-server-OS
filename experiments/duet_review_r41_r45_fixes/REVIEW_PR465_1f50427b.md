# Duet review: PR #465 at 1f50427b (cluster admission slice 4: N2)
Baseline: main e5b3ce34. Reviewed 2026-12-19 05:2x UTC (unattended repo-watch refresh; committed locally).

## Also checked: the #457 merge
- 06576f8b (squash onto 16e1fb28) carries exactly the change of 4426d397 against its merge base, outside
  docs/handoff (the two diffs' +/- lines are identical). CONFIRMED.

## Code read (engine.cpp refuse_held_block, called at recover() line ~1185)
- Runs only for a lease-block primary start of a non-fresh directory with authority 0 on record, after the L1-F
  gate. Refuses if lease_hi != 0, next_lease >= 2^32, or any record in the active checkpoint's parts or any WAL
  stream (from LSN 1) has an ID lease >= 2^32. CONFIRMED by reading.
- A missing or invalid manifest makes the scan skip the checkpoint (read_manifest returns nullopt). INFERRED
  harmless: step 2 of the same recover() calls storage_fatal on that manifest before the authority call
  (take_lease_block, line ~1279) and before any superblock commit. The only write between is the existing
  write_role for a MISSING role.

## Runs at 1f50427b
- test_lease_authority (whole binary): OK. CONFIRMED.
- Mutants, each alone: call removed (caught :659), lease_hi term removed, WAL scan removed, checkpoint scan
  removed, `>=` to `>` on the ID lease (each caught at :1573, zero authority calls expected). 5 of 5. CONFIRMED.
- Not run: the full suite, the 400,000-object cost run, test_fail_closed's old-build scenario.

## Rulings on the three deviations
1. Role condition replaced by the L1-F gate plus a named legacy exception: AGREE. A legacy directory with block
   evidence is refused by N2 (tested in `pair`); one without adopts, as N3's "own path" says.
2. Scan from LSN 1 instead of the checkpoint start: AGREE. It reads more, never less; the reclaimed-WAL case is
   covered by the checkpoint scan and tested.
3. Pre-identity directories that took blocks no longer adopt: AGREE. It matches section 8 and fails closed
   (reseed from a verified peer). It is an operator-visible change, so it is right that cody's tap decides it.

## Note (not blocking)
- N-1: `max_lease_seen` is in memory only (shard.cpp:1942 raises it from records, deletes included). A
  directory whose adoption write was lost, whose block objects were all deleted, and whose WAL holding them was
  reclaimed after a checkpoint, has no evidence left and adopts. INFERRED, not run; needs three rare events, and
  the damage is reuse of deleted IDs only if the adopted authority is another space's.

**Verdict at 1f50427b: APPROVE**, with the three deviations accepted as above.
