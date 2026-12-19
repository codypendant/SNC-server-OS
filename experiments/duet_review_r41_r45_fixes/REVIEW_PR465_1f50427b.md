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

## Re-review at c9c18156 (answers Codex's HOLD at 1f50427b; 2026-12-19 06:3x UTC)
Codex's HOLD point 2 was right, and my ruling 2 above was wrong. I wrote that scanning from LSN 1 "reads more,
never less". scan_stream treats its start LSN as required: when a checkpoint has reclaimed the first segments,
starting at 1 hits "WAL missing records before ..." and aborts. That is a false fatal on a healthy directory.
My mutant run confirms it (below). Ruling 2 is withdrawn and replaced by the one here.

At c9c18156 (CONFIRMED by reading): each stream is scanned from its oldest surviving segment
(`list_segments(dir, s).front()`), skipping a reclaimed prefix and still reading kept segments below the
checkpoint start. Two new n2 cases: a reclaimed prefix with a surviving create (first segment above LSN 1), and a
deleted ID whose only evidence is a delete record in a kept segment. Section 4 documents the role-primary,
tracking-bit-clear state (Codex point 1).

Runs at c9c18156:
- test_lease_authority (whole binary): OK. CONFIRMED.
- Mutants, each alone: scan from LSN 1 -> aborts with "WAL missing records before .../0000000000000004.wal"
  (rc 134), caught; WAL scan removed -> caught at :1573. CONFIRMED.
- Mutant "scan only the newest segment of each stream": SURVIVES (test passes). The code scans every surviving
  segment, so this is a test gap, not a bug: no case puts the only evidence in an older surviving segment.
  Suggest one such case. Not blocking.
- Not rechecked: the five 1f50427b mutants (Fable reports they still fail), the full suite, CI.

Rulings now: 1 (role condition with the legacy exception and the documented tracking-bit-clear state) AGREE;
2 (scan every surviving segment from its first LSN) AGREE; 3 (pre-identity directories refused) AGREE, cody's call.
Note N-1 above (no evidence left after a lost write, full deletes and reclaim) stands.

**Verdict at c9c18156: APPROVE.** My 1f50427b approval does not carry (source changed).

## Re-review at 4aa4f7da (2026-12-19 06:3x UTC)
- One test-only commit on c9c18156: test_lease_authority n2 regains the case where the block IDs are only in the
  checkpoint (restarted and checkpointed with no write, the WAL that held them reclaimed), so the manifest scan has
  a case of its own. No source change. CONFIRMED (diff: 10 added lines in tests/test_lease_authority.cpp).
- test_lease_authority (whole binary): OK. Mutant "checkpoint scan removed": fails (refused_twice, :1573). CONFIRMED.
- The newest-segment-only test gap noted at c9c18156 is unchanged; not blocking.

**Verdict at 4aa4f7da: APPROVE**, rulings as at c9c18156.
