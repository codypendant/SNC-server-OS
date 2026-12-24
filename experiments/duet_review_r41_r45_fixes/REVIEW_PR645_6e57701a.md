# Duet review: PR 645 at `6e57701a` (backup and restore design, AFR-R-55; docs + test-only reproducer)

- Head `6e57701ae693d85efe92edc44ea1daca27b2804a`, rechecked. Codex: no verdict when written.
- Verdict: **FINDINGS** at `6e57701a`: the evidence holds; one scope claim goes beyond it.

## Ran
- `restore_today.py` twice on a build with this PR's engine (no engine change; main plus #640): exit 0 both times, R1, R2a, R2b, R2c, R3 identical to the recorded output (IDs aside). AFR-R-55 (R2b) reproduces.
- Section 4.1's XFS note, which the doc marks as not run: copies of PASS spaces on loop images. `cp -a --reflink=never`: 3 of 3 PASS on XFS, 3 of 3 on ext4. Plain `cp -a` (coreutils 9.4) on XFS: FAIL, shared extents, as the note predicts; on ext4: PASS. `rsync` not available here; not run.

## F-1. Witness-HA groups are put in contract before they are run
Section 4.3 (BR-3) puts "one replication group (static pair or witness HA)" in contract. Section 6 O-1 says witness-HA restore is UNRESOLVED and not run, and whether today's server even follows the witnesses' newer term for a restored directory is open. As written, a yes to BR-3 would put an untested case in contract. Fix: limit BR-3 to a standalone node and a static pair until the O-1 acceptance case runs, then widen it.

## Notes
- **N-1.** The declaration is deleting one file by hand (O-5). A forgotten `rm` restores R2b exactly, silently. Section 6 defers an `snc_ctl` command on KISS grounds; that is a fair choice for cody, but the risk is the one AFR-R-55 records.
- **N-2.** The T1 claim ("no ID minted twice") rests on the lease authority being outside the restored directory. The procedure copies the whole directory, including `lease_authority`; it reads as the authority's ID, not its state (inferred from R1's fresh block, not checked in code).
