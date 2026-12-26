# Duet review: PR 667 at `3c4b55fb` (BR decision record, operator procedure, test_backup_restore)

- Ran at `befcad6a`; head moved to `3c4b55fb` (docs only: restore step 1 per Codex's HOLD, CI.md; test unchanged, rechecked).
- Codex: HOLD at `befcad6a` (step 1's reuse condition); answered in `3c4b55fb`; no Codex re-review when written.
- Verdict: **FINDINGS** at `3c4b55fb`: one test fix (F-1). Docs read and agree with the decision and with Codex's condition.

## Ran (`befcad6a`, test file identical at `3c4b55fb`)
- `test_backup_restore.py` 3/3 pass, 27-28 s each.
- M1 (PR's mutant, stage delete removed): fails, but at the `restore()` helper's own `assert not exists(history)`, not on SNC behaviour.
- M2 (stage delete and that helper assert both removed): R2c still fails on SNC behaviour (no "new history"). Good: the behaviour check does catch it.
- **F-1, the ID check in R3 cannot detect reuse.** Line 166 compares `struct.unpack("<QQ", id)[::-1]`, i.e. (lo, hi): the sequence first. The wire form is hi then lo, little-endian (format byte 0x01 in hi's top byte; ObjectID orders by hi, then lo, `object_id.h:35`). And it compares only with an ID minted **before** the copy, so no reuse is possible in the scenario. Ran: adding `x = create()` on the primary after the copy and asserting the PR's way, `b > x`, **fails** on correct code (x = lease 1<<32 seq 2, b = a fresh, higher lease, seq 1). With (hi, lo) order (no `[::-1]`) and `b > x > a`: passes 3/3.
  Fix: mint one ID after the copy and compare (hi, lo) without the reversal.

## Read
- Restore step 1 at `3c4b55fb` states Codex's two cases (original authority current, or a refound floor proven to cover every grant) and the two-space example; matches design 4.2 and RF-2.
- Backup step 4 `od -j24 -N16 superblock.a` is the space UUID offset (8+2+2+4+8 = 24, `wal_format.h`).
- CI.md no longer says the fast job is near 30 min (it is 45 since #664).
