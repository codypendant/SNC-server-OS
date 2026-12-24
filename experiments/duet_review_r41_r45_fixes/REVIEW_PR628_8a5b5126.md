# Duet review: PR 628 at `8a5b5126` (storage file-system paper, docs only)

- Head: `8a5b51262ee68ac79f1f9da56c89be2da847ddd1`, rechecked before writing. Main at `e6847c65`.
- Codex: HOLD at this head (ZIL scope: an earlier broken log block hides a later one; mirror "closed" overstated). We agree by reading and add the items below.
- Verdict: **FINDINGS**. The direction (stay on ext4/XFS, keep K2) is supported; the paper needs these corrections before it becomes a decision record.

## F-1. FS-1 has no enforcement (CONFIRMED by reading code at this head)
SNC never checks the file system, and a WAL open that the file system refuses with `EINVAL` under `O_DIRECT` silently reopens buffered (`src/core/storage.cpp:1006`). The contract says the same (`AFR_001_DURABILITY_CONTRACT.md` 2.7: "Today nothing enforces it"; proposed statfs gate). So on ZFS or btrfs SNC starts, runs, and claims nothing to the operator. Section 8 item 4 ("guarantees are not claimed there") relies on a refusal that does not exist. Ask: FS-1 should include the contract's proposed gate (statfs ext4/xfs else refuse unless accepted; `EINVAL` fatal). Not run on ZFS or btrfs.

## F-2. Q5's ZFS FIEMAP errno is wrong (read + ran a control)
The VFS handles `FS_IOC_FIEMAP` itself before any file-system ioctl and returns `EOPNOTSUPP` when `i_op->fiemap` is missing (Linux v6.8 `fs/ioctl.c` 207-208, 810-811). OpenZFS master defines no fiemap handler (no match in `zpl_file.c`, `zpl_inode.c`). The `ENOTTY` returns in `zpl_file.c` are for other ioctls (`FS_IOC_GETFSUUID` etc.). Control ran here on kernel 6.18: tmpfs (no fiemap handler) answers `ENOTSUP` (= `EOPNOTSUPP`); ext4 answers OK. ZFS itself not run. #623 should treat any FIEMAP error as UNCHECKED, not a list of errnos.

## F-3. btrfs buffered fallback version (read)
The "if the inode requires data checksum, just fallback to buffered IO" check is absent from mainline `fs/btrfs/direct-io.c` at v6.14 and present at v6.15 and v6.16. Stable backports to 6.14.y not checked. Say "6.15 (mainline)".

## F-4. "24 silent losses in 1,200 trials" has no source we can find (UNRESOLVED)
Labelled FACT-SNC with `AFR_D02_END_OF_LOG_DESIGN.md` line 1, which is the title. Not found in main, #612, or any d02/k2 branch. Give the path or relabel.

## F-5. The mirror's shared-power-cut objection applies to K2 too (INFERRED)
K2's watermark is on the same device as the flush it protects. A device that drops its volatile cache on power loss can lose both writes, which K2 cannot detect. So PLP (or cache off) is a precondition for every single-host candidate, not a point against the mirror alone. Q2 and section 8 should say so.

## Answers
- **Q1:** agree by reading (`zil.c` 492, 1357), with Codex's scope correction.
- **Q4 (read, not tested):** checkpoint load checks the part header (magic, stream, space uuid, seq), every record's CRC, and the object count against the manifest (`storage.cpp` 943-967, 1379; `engine.cpp` 1354, 1418). Zeros from a lost write refuse. Not checked: `p.bytes`, and no content digest in the manifest. A lost write in a fresh part file that exposes an older checkpoint's valid records at a record boundary, with the same count, would load. Unlikely, not excluded. Suggest a per-part digest in the manifest as an AFR item.
- **Q3, Q6:** agree by reading. **Q7:** not researched.
- **Owner decisions:** FS-1 yes, with F-1's gate; FS-2, FS-3, FS-4 yes.
