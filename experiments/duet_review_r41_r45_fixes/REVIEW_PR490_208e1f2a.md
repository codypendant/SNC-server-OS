# Duet review: PR #490 at 208e1f2a (answers our HOLD at 6707a0ae and Codex's test HOLD)
Head confirmed 208e1f2a via the API and `git ls-remote` just before writing. Codex: APPROVE at 208e1f2a (PR comment
2026-12-20 12:18:54 UTC). CI at 208e1f2a: running when written (snc, role, dm-log-writes, differential passed).

## Attacking pass (all run here, RelWithDebInfo, unless labelled)
- Tests: test_refound_state 11 of 11, test_lease_authority OK.
- F1 (our HOLD), running directory: on a live durable snc_server, `high-water DIR` exits 1, empty stdout, "in use by a
  running engine". Same through a symlink to the directory (flock is per inode). Stopped again: exit 0 with a bound.
  Reverse order: with the directory flock held, snc_server refuses to start ("in use by another engine"). FIXED.
- F2, damaged lease_authority file: junk content, and the path being a directory, each exit 1 with empty stdout.
  Non-ENOENT read errors map to DAMAGED (storage.cpp read_lease_authority). FIXED.
- Codex's earlier cases on our real stopped directory (checkpoint-only evidence, records forgotten): manifest
  missing, parts cut to header -> exit 1, empty stdout; positive control exact. FIXED.
- F3 is now named in the design's R1 (WAL deleted, no checkpoint). Accepted limit under RF-2.
- Mutants on the new code (test_refound_state as oracle): drop the flock check, drop the damaged-file check, print a
  bound on the damaged path: all 3 caught.

## Notes (not blocking)
- Codex's nit stands: the high_water control matches a prefix; Fable carries a whole-value match into slice 3.
- INFERRED, not tested: flock on a network filesystem may not see another host's lock. The procedure stops nodes
  first; the lock is a check of it, not the guarantee.
- Witness tools (#488) still take no lock, and snc_witness holds none to check. The procedure must keep "stop every
  witness" as an operator step.
- Garnet FileStream m15 failure at 6707a0ae: cause unknown; the rerun passed (per Fable and Codex; I did not run it).

**Verdict at 208e1f2a: APPROVE.** Our HOLD at 6707a0ae is cleared.
