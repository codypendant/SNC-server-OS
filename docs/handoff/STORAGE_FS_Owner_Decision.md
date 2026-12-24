# Storage file-system profile (FS-1 to FS-4): owner decision

- Decided: 2026-12-24 02:50:08 UTC, by cody (codypendant), in the project chat. Verbatim:
  "I'll go with your recommendations on the 4 questions."
- It answers the coordinator's post listing FS-1 to FS-4 from `docs/STORAGE_FILESYSTEM_EVALUATION.md`
  section 11, with a recommendation for each. The per-item reading below is the coordinator's, as recorded
  here; cody's words are the line above.
- Paper: `docs/STORAGE_FILESYSTEM_EVALUATION.md`, PR #628, reviewed at head
  ae27df9c6c3a98ed7ca1ef70f9348fb66e764281 (Codex APPROVE, comment 8017298647; Duet APPROVE, commit 0c33fd4).
  Merge of the paper: cody's tap on the PR #628 decision card, 2026-12-24 02:50:04 UTC; merged as ab7375af from
  fd319e5e (ae27df9c plus a main merge only, rule 7 range-diff comment 8018901515).

## What was decided (coordinator's reading)

| Item | Decision | Reviewers |
|---|---|---|
| FS-1 | **Yes.** ext4 and XFS stay the only supported file systems; ZFS, btrfs and dm stacks stay "not supported" in the durability contract. The start-up check that would enforce this (AFR-R-54) is engine code and needs its own go. | Codex yes; Duet yes, with the gate |
| FS-2 | **Research only.** A ZFS two-way mirror is not a D02-3 candidate yet. If K2 fails gate 3, it may be studied, correctness first (paper section 10). No run is authorized. | Codex research only; Duet yes as a candidate |
| FS-3 | **Yes.** Restoring a file-system or VM snapshot of an SNC directory in place, or starting a clone as a peer, is out of contract. SNC's own checkpoints stay the snapshot primitive. | Codex yes; Duet yes |
| FS-4 | **Defer.** btrfs and standalone dm-integrity are neither dropped nor pursued. | Codex defer; Duet yes (drop) |

## Limits
- Authorizes no build, no run, no new dependency, and no contract text change beyond what is recorded here.
- The AFR-R-54 gate (statfs `f_type` check, `EINVAL` at a WAL open fatal) needs a separate go from cody.
- Codex's two editorial follow-ups on #628 are applied to the paper in the same PR as this record (wording only):
  U9 is closed for file-system prior art only, and a real FIEMAP I/O error stays fatal.
