# Duet review: PR #512 (lease blocks slice 2: counter mode removed, every node names its authority)
First head 5f78c9e0; final 929bb273 (answers Codex's HOLD at 5f78c9e0). Head confirmed via the API before writing.
Codex: HOLD at 5f78c9e0 (03:12:55 UTC); no Codex verdict at 929bb273 yet. CI at 5f78c9e0: 14 success, 3 skipped.

## Honest note
Codex's HOLD (rebind ran before AD-1, so a counter directory carrying old standby evidence got its records
rewritten, then was refused) is the same write-before-refuse pattern I noted on #495 and called harmless. It isn't
harmless when the later refusal is the one that keeps a directory out. I missed it here.

## Run here (RelWithDebInfo)
- **A real counter directory from the previous binary** (main d84caa37, no lease flags, 100 creates, HEALTH
  leases=0-0, counter warning printed), started by this PR's snc_server: with a named authority, refused by AD-1,
  files byte-identical, **zero lease requests** to a listening authority; without one, exit 2 at parse. Removing
  either superblock copy: still refused by AD-1. CONFIRMED.
- snc_server: no lease source or no ID refuses at parse (exit 2), --control included; `--versions` still works.
- Deliberate breaks at 5f78c9e0 (oracle test_lease_authority + test_lease_blocks): AD-1 call removed, AD-2 removed,
  replay refusal removed, engine allows an unnamed authority, N2 removed: all 5 caught. The authority comparison in
  take_lease_block made optional: survives, equivalent now (start refuses ID 0 first).
- Full suite at 5f78c9e0 (ctest -j6): 9 failures beside test_pilot; all 9 rerun serially pass (load flakes;
  test_ports once more after I killed stray processes, then passed). Changed tests at 929bb273 pass.
- Codex's ordering fix at 929bb273: AD-1 and AD-2 now run before the rebind. Confirmed by reading.

## Finding (HOLD): the rebind still writes before later refusals
After the rebind, recover() can still refuse: damaged/mismatched authority, a standby with data but no history file,
a legacy directory without --adopt-role, the standby-records-unverified check, N2, a bad manifest, a type-catalog
mismatch, a cluster remap. Ran one: **a verified standby (0, L) whose history file is gone, started with a matching
--rebind-authority L:NEW@F: refused ("holds data but no history file ... reseed it"), but its lease_authority file
was rewritten to NEW first (records (0, NEW), files changed).** CONFIRMED (temporary probe in test_lease_authority's
T16 fixture). Low harm here (the refusal says reseed), but it contradicts the head's own claim that "a rebind can no
longer rewrite records before a refusal", and it is Codex's principle. Fix: do the rebind's checks where it is now
and its two writes as the last step before step 7, after every refusal (or compute first, write last); add the
no-history case above to refused_untouched.

**Verdict at 929bb273: HOLD** (one ordering fix; the rest of the slice holds up under attack).
