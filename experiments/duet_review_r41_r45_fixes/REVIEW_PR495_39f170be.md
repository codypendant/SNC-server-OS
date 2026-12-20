# Duet review: PR #495 (refound slice 3: snc_server --rebind-authority OLD:NEW@F) at 39f170be
Baseline: main 7a938b9e (#490 merged; matches 208e1f2a outside docs/handoff). First head 3dd8b7b2; final 39f170be,
confirmed via the API before writing. Codex: HOLD at 3dd8b7b2 (15:41 UTC); no Codex verdict at 39f170be yet.
CI at 39f170be: running (9 success, 5 in progress, 3 skipped).

## Honest note first
My own attacking pass at 3dd8b7b2 did **not** find Codex's hole (a fresh `init` directory with a leftover
lease_authority file naming NEW passes the rebind as a no-op, then recovery deletes the file and starts a new empty
space). I read the fresh path, saw the test "fresh directory refused", and did not attack fresh-with-leftover-files.
Codex is right (CONFIRMED: removing the fix at 39f170be makes `test_lease_authority rebind` fail on the new
leftover-NEW case, i.e. the 3dd8b7b2 behaviour).

## What I ran (RelWithDebInfo)
- Tests at 39f170be: test_lease_authority (all, incl. rebind), test_refound_state 13 of 13 (incl. procedure,
  rebindflag). All pass.
- Attack probes on a real primary directory with a checkpoint (records (OLD, missing)), flag OLD:NEW@hw:
  - manifest missing: refused, files byte-identical, zero block requests.
  - lease_authority file damaged: refused, files identical, zero block requests.
  - F exactly equal to the high-water: starts; first NEW block starts at F; records become (NEW, missing).
- Read: the rebind runs after the directory flock (a running directory is refused earlier). Every write comes after
  the floor check, whose scan also runs list_streams, so a damaged wal/ is still refused before any write
  (AFR-R-38 holds; INFERRED from reading, not run). A seeded standby gets (NEW, NEW) from the seed, so the flag is a
  no-op there (INFERRED from seed.cpp:310-319, not run).

## Deliberate breaks (14 at 3dd8b7b2, 2 more at 39f170be; oracle: rebind + procedure + rebindflag)
Caught: foreign record, no record, floor check off, floor `>=`, file not rewritten, superblock value not changed,
no-op path removed, --lease-authority must equal NEW, and the new fresh refusal.
Survive (test gaps; behaviour is right as written, I checked the first by probe):
- Damaged lease_authority refusal removed: no test gives a damaged file with the flag.
- Parse refusals for OLD == NEW and F < 2^32: rebindflag runs them without --data-dir, so the later "needs
  --data-dir" check exits 2 either way and the test can't tell which check refused.
- Superblock write removed, or written without a generation bump: later startup commits the same value, and no test
  tears a superblock write. Harmless here; the bump is what keeps the older copy intact.
- `colon < at` removed: INFERRED equivalent (the hex checks reject the reversed form).

**Verdict at 39f170be: APPROVE**, with the test-gap notes above (three small tests would close them). Codex's HOLD
fix is verified; his verdict on 39f170be is not in yet.
