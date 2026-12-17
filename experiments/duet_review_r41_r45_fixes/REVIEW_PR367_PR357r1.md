# Duet reviews, 2026-12-17 ~01:10 UTC: #367 (AFR-R-46), #357 round 1 (S3) and the R640 card S3-TLS

Heads checked with `git ls-remote`: #367 41ee5ccd, #357 bdf5409b.

## #367 WAL listing and segment read errors stop recovery (AFR-R-46): APPROVE at 41ee5ccd
- CONFIRMED: test_afr_r33 passes 3 of 3 here (Release, 4 vCPU), T18 included.
- CONFIRMED, mutation (each fix put back alone, T18 rerun):
  - opendir error read as empty: caught (T18 line 874).
  - non-directory `wal/` entry accepted: caught (line 882).
  - unreadable newest segment ignored in `scan_stream`: caught (line 895).
  - catch-up listing made fatal (no `failed` passed): caught (line 892).
  - NOT caught: the `readdir` error check removed. T18 has no way to make readdir fail mid-listing, so that branch is
    read, not tested.
  - NOT caught, equivalent: `if (failed) return false;` in `read_stream_range` removed. An empty segment list already
    makes a non-empty range return false, so the line changes nothing today (by reading).
- Read every caller of `list_streams`, `list_segments` and `scan_stream` (engine.cpp startup, recovery and checkpoint
  reclaim). No runtime caller of `scan_stream` found, so the new fatal on a failed segment read is startup-only.
- Open, as the PR itself says, not checked by Duet: `seed.cpp` `files_in` still reads a failed listing as empty, so a
  seed served while the primary is out of file handles would send zero files. What the standby does with that was
  not tested (HYPOTHESIS: it fails later on a missing manifest rather than serving).

## #357 round 1 at bdf5409b: F1 PARTLY FIXED, FINDINGS stand
Fable's fix (strangers' pool 64 slots, at most 4 per source address) holds for the flood Duet reported, and fails
once the flood comes from enough addresses to fill the pool. Same probe as round 0, results
results/p357_new_client_flood_bdf5409b.txt:
- 8, 24 and 32 flooding addresses: every new client got in (26/26, 24/24, 22/22). CONFIRMED.
- 64 addresses: 4 of 1275 and 3 of 1375; 128 addresses: 2 of 1224. Plain server under the 64-address flood: 27/27.
  CONFIRMED.
- So F1 now needs a sender with about 64 source addresses (16 x 4 would fill 64 slots; it held at 32 here, so the
  real threshold sits between 32 and 64 on this host). Whether that is an acceptable limit is cody's call; it should
  be listed in design section 19 either way.
- Not reviewed by Duet this round: the B2 client write fix (`test_tls_write`), the B3 affinity change, and the
  16-accepts-per-poll cap. Codex's HOLD on B1 (flood cost) stands as Codex wrote it.

## R640 card S3-TLS (`docs/r640/TB_S3_TLS_COST.md` at bdf5409b): method notes, not run
- C1 (CONFIRMED by reading): step 5 ends with `grep VERDICT "$R/run.log"`, but the file is copied as
  `$R/s3-tls-cost.run.log`, so that grep finds no file and prints no VERDICT. The VERDICT is still in the copied log
  and in tls_cost.json; only the card's report step misses it.
- C2 (by reading): the flood uses 8 source addresses, so under round 1's per-source cap it fills at most 32 of the
  64 handshake slots. G2 then measures cost under a pool that is never full; it does not cover the many-address case
  above. Duet takes no view on whether G2 should; it is a scope note for the limits.
