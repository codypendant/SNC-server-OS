# Duet review: PR #490 redone after Codex's HOLD, at 6707a0ae
Baseline: main c9475a44. Head confirmed 6707a0ae via the API just before writing. Supersedes our APPROVE at f156d9b2
(REVIEW_PR490_f156d9b2.md), which is **withdrawn**: Codex was right and we missed it.

## 1. Codex's HOLD at f156d9b2 (PR comment, 2026-12-20 11:46 UTC): both findings CONFIRMED on real directories
Reproduced on a real stopped directory built by test_lease_authority n2 ("block IDs only in the checkpoint", WAL
reclaimed, authority records forgotten; positive control high_water=5759565826, the expected value):
- Manifest missing: `lease_high_water` = 1, `snc_ctl high-water` exit 0.
- One manifest byte flipped (CRC fails): same, 1 and exit 0.
- Every checkpoint part cut to its header: same, 1 and exit 0 (scan_part's count was ignored).
So an operator following the procedure could take F from a bound that silently left out the checkpoint.

## 2. Why our f156d9b2 review missed them (facts from our own file, then one inference)
- FACT: we checked that the moved N2 scan decides the same as before, ran the author's tests, and ran 11 mutants.
  Every mutant removed or weakened a check that already existed. A check that was never written can't be found that
  way, and we fed the tool no damaged checkpoint at all.
- FACT: we reviewed this same scan in #465 inside `refuse_held_block`. There the silent skip is harmless, because
  recovery stops on a bad manifest right after (engine.cpp ~1184 then ~1215, nothing durable written about the
  lease in between). When the scan moved into a standalone evidence tool, we did not ask the question again.
- FACT: on #488 the finding was the same class (damaged evidence read in part). We did not carry it to #490.
- INFERRED: the common cause with #481 rev 2 and 3a is the same habit: we confirm what the change claims and what
  its tests cover, more than we attack it with hostile inputs. Codex compiled the paths with stubs and fed bad files.

## 3. Redo at 6707a0ae, trying to break it
Fix: `lease_high_water` throws unless the manifest reads whole, its seq is the superblock's active checkpoint and its
UUID is the superblock's; each part's image count must equal the manifest's. CLI prints the reason and exits 1.
- Tests: test_refound_state 11 of 11, test_lease_authority OK (includes the new hw_damaged).
- My probes on the same real directory at 6707a0ae: manifest missing, manifest byte flipped, parts cut to header,
  whole ckpt dir removed -> each exit 1, no bound printed. Part cut mid-record -> scan_part's storage_fatal, exit 134
  (abort), no bound. Control still exact. CONFIRMED.
- In-memory change is display-only: `lease_block()` is read only by HEALTH/STATUS printing in snc_server.cpp
  (CONFIRMED by grep).

### New findings (ours)
- **F1, should fix before merge: high-water reads a running directory.** A live snc_server holds an exclusive
  flock on its data directory (engine.cpp ~1017-1024). `snc_ctl high-water` takes no lock: on a running durable node
  it printed a bound and exited 0 (CONFIRMED at f156d9b2 and again at 6707a0ae). The design's safety argument rests on
  every node being stopped first; the tool can see when one isn't and should refuse (try the same flock, non-blocking;
  refuse if held). Impact INFERRED small in the normal order (witnesses stopped first, so a running node mints only
  inside its lease_hi, which the bound includes), but it is a precondition the tool can check for free, the same
  principle as Codex's findings.
- **F2, minor: a damaged lease_authority file still prints a full bound line, then exit 1.** An operator copying
  numbers can take it. Print the reason only, as for the checkpoint case.
- **F3, a limit, not this PR's to fix: WAL removed, no checkpoint.** With the block IDs only in the WAL and the
  segments deleted, high-water printed 1 and exit 0 (CONFIRMED). Nothing in the superblock records how far the WAL
  went, so neither the tool nor, INFERRED from reading engine.cpp (no check found, engine not run), recovery can
  tell. This sits under RF-2's accepted limit (lost evidence); worth one line in the design's R1/R4 so it is named.
- Witness side (#488, merged): `snc_witness` takes no lock on its state file, so `witness-state`/`refound-state`
  can't tell a running witness either. No change asked; noted for the procedure.

**Verdict at 6707a0ae: HOLD on F1** (small: refuse a locked directory; F2 in the same change). Codex's two findings are
fixed and verified.
