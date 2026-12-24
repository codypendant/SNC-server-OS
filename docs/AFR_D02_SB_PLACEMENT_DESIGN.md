# AFR-D-02: superblock slot placement (design proposal)

**Status: PROPOSED.** Design only. Nothing here is built until Codex and Duet have reviewed it and cody says yes.
It changes how a new space's superblock files are allocated and adds a start-up check. It changes no byte of the
on-disk format (section 5).

Labels: FACT-RUN (measured), SRC (read in a primary source, cited), INF (inferred), HYP (not checked).

## 1. Problem

The R640 card D02-SB-SPACING came back UNQUALIFIED on Q3 (`docs/r640/D02_SB_SPACING_RESULT.md`). Inside each file
the slots are exactly `M` = 4,202,496 bytes apart. Between the files, `superblock.a`@M and `superblock.b`@0 are
4,186,112 bytes apart on the device, 16 KiB short of `M`, in all 5 spaces [FACT-RUN].

The cause is structural. Init sizes both files with `ftruncate`, which allocates no blocks
(`init_superblock_files`, `src/core/storage.cpp`). Blocks are allocated at the first write to each slot, where ext4
chooses. Nothing in SNC sets where `superblock.b` lands relative to `superblock.a`. The design text's claim that the
spacing holds "however the two files are placed on the device" (`docs/AFR_001_D02_CRASH_DESIGN.md` section 2,
"Slot spacing") is wrong as written. The design states limit (2), that file offsets do not promise device
placement, but it does not close it.

## 2. What the spacing must guarantee

The four-slot rule (crash design section 2) needs one property from the spacing. The table row "Another write ...
misdirected onto a slot" states it: **one misdirected write destroys at most one copy of any generation.**
Generation `g` lives in slot `g mod 2` of both files, so the two copies of one generation are `a`@k and `b`@k. The
requirement is therefore:

> **P.** For k = 0 and k = 1, the device distance between `superblock.a`@k and `superblock.b`@k is at least `M`,
> and each slot's 8 KiB is one contiguous device range.

The card's Q3 asked for more: every two of the four slots at least `M` apart. A single write that covers `a`@1 and
`b`@0 destroys one copy of generation `G` and one copy of `G ± 1`. Each generation keeps one copy, so this is the
single fault the four-slot table already absorbs [INF]. Section 6, case B1, walks the crash sequences.

Against P, the R640 data passes: in all 5 spaces, `a`@0 to `b`@0 and `a`@M to `b`@M are 8,388,608 bytes apart
[FACT-RUN]. That is luck of the allocator, not a guarantee (section 1).

Two decisions for cody follow from this. Neither is a reinterpretation of the R640 verdict, which stays
UNQUALIFIED under the card as written:
- **D-P1.** Restate the requirement as P (same-generation pairs) instead of Q3 (all pairs).
- **D-P2.** Amend the card's Q3 to P as a versioned amendment. The original card and verdict stay on record.
  Re-judging the existing evidence under P needs no new R640 run.

## 3. Prior art [SRC]

Systems that own the whole device put their copies at fixed device offsets:
- btrfs keeps the primary superblock at 64 KiB and mirrors at 64 MiB and 256 GiB, "if these locations are valid"
  ([btrfs on-disk format](https://btrfs.readthedocs.io/en/latest/dev/On-disk-format.html)).
- OpenZFS writes four vdev labels, two at the start of the device and two at the end
  (`module/zfs/vdev_label.c`, header comment; already cited in the crash design section 2).

SNC cannot do this. It is a set of files on someone else's file system and does not choose device offsets.

Systems that keep their copies as files leave placement to the operator:
- Oracle "strongly recommends that your database has a minimum of two control files and that they are located on
  separate physical disks". It writes to all of them, and a damaged one is restored from an intact copy. The
  documentation describes no check that the copies really are on separate disks
  ([Oracle 21c, Managing Control Files](https://docs.oracle.com/en/database/oracle/oracle-database/21/admin/managing-control-files.html)).

The kernel gives a way to see placement after the fact. `FIEMAP` returns each extent's `fe_physical`, the "byte
offset of extent on disk", and with `FIEMAP_FLAG_SYNC` it syncs the file first. Flags mark extents whose location is
unknown, encoded, inline, unwritten or shared
([kernel FIEMAP doc](https://docs.kernel.org/filesystems/fiemap.html)). `filefrag -v`, which the card used, is this
ioctl.

We found no system that verifies the device placement of its own metadata copies inside a file system. The check
in section 4 is ours.

## 4. Options

### Option A: one file, four slots at 0, M, 2M, 3M

Put all four slots in one file. Put generation-even copies at 0 and 2M and generation-odd copies at M and 3M, so
the two copies of each generation are 2M apart in the file.

- **It still depends on ext4 [INF].** File offsets in one file promise device offsets no more than two files do.
  Under `ftruncate` the four slots get blocks wherever ext4 puts them at first write. With `fallocate` ext4 usually
  gives one run, but on a fragmented file system it may split the range into several extents in any order. So
  option A needs the same allocation step and the same check as option B. The only thing it removes is the second
  inode.
- **It loses the second inode.** The crash design chose two files over one so that a lost update to one file's
  extent metadata leaves the other file's slots intact ("Two files rather than one"). Option A gives that up.
- **It is a format change.** The read path must recognize a new layout and refuse the old one, or migrate. Every
  existing space would need a migration step or a reseed, in both engines.

### Option B: keep two files; allocate at init and check placement (recommended)

1. **Allocate at init.** `init_superblock_files` calls `fallocate(fd, 0, 0, 2M)` on each file instead of
   `ftruncate`. If the file system refuses `fallocate` (`EOPNOTSUPP`), it falls back to `ftruncate`, as today. The
   file length and contents are unchanged: 8 MiB + 16 KiB of zeros until generation 1 and 2 are written.
2. **Check P at init before any slot is written.** After `fallocate` and the file and directory syncs, and before
   generation 1 is written, read both files' extent maps with `FIEMAP_FLAG_SYNC` and check:
   - each slot's 8 KiB maps to one contiguous device range;
   - no extent covering a slot is flagged `UNKNOWN`, `DELALLOC`, `ENCODED`, `DATA_INLINE`, `NOT_ALIGNED` or
     `SHARED`. `UNWRITTEN` is accepted: it is what `fallocate` returns, and the blocks already have a device
     location;
   - P holds for k = 0 and k = 1.
   An init that fails this writes no slot, so the directory stays "init incomplete" (crash design rule 3) and holds
   no valid copy. A crash before or during the check leaves the same state. The next start runs init again; on
   ext4 and XFS `fallocate` over already-allocated blocks changes nothing, so the check sees the same placement and
   refuses again until the operator acts. Seeds create the files through the same helper and get the same check.
3. **Check P again at every start, before recovery writes anything or serves.** This is the first step after the
   superblock read, ahead of rule 4's restore and the boot write. FAIL refuses the start, for every space, old or
   new. So no path admits a space whose placement fails: not an interrupted init, not a seed, not a space created
   by an older build. Unwritten slot extents are handled as in step 2. A slot that is still `UNWRITTEN` after init
   has never held a copy, so the read rules already treat it as empty; its location still counts for P.
4. **UNCHECKED.** When the extent map cannot be read (`FIEMAP` unsupported) or the file system is not ext4 or XFS
   (statfs `f_type`), the result is UNCHECKED. tmpfs has no block device under it, so the misdirected-write fault
   does not apply. It counts as PASS and says so in the log. Any other UNCHECKED refuses unless the operator passes
   `--sb-placement unchecked`, which the start log records. Tests on other file systems pass that flag. The design
   does not ask for this flag in a qualified profile (`bench/profile_check.py`). The flag and its spelling are
   decision D-P3.
5. **The start line** prints the four device offsets and PASS, FAIL or UNCHECKED, so a card can read placement from
   the log instead of from `filefrag`.

Why `fallocate` helps [INF]: if each file is one contiguous device run of `2M` bytes, the two runs cannot overlap,
so `a`@k and `b`@k are at least `2M` apart, more than P needs. `fallocate` makes that the usual case. The check
makes it a verified one, and the refusals in steps 2 and 3 cover the case where it fails.

Rejected: retrying the allocation (delete and re-create `superblock.b` until P holds). It adds a loop over a
condition SNC does not control, and a fragmented file system may never satisfy it.

**Recommendation: option B.** It needs no format change and keeps the second inode. Option A would need the same
allocation and check anyway (section 4, option A), so it adds a migration without removing anything.

### Does the single file of option A depend on one contiguous extent?

Coordinator's question, answered directly: yes. Option A's spacing holds only if the file's four slots land at
device offsets that keep the file's internal distances. ext4 promises that only inside one extent. An ext4 extent
covers at most 128 MiB of initialized blocks, so 16 MiB + 32 KiB fits in one extent, but the allocator may still
split it when free space is fragmented [SRC partly: ext4 extent length limit; INF: split behaviour]. The only way to
know is the same `FIEMAP` check, so option A needs the same refusal at init as option B.

## 5. Format and upgrade impact

- **No format change.** File names, sizes, slot offsets, slot contents, CRCs and the read rules are unchanged.
  Old builds read new spaces and new builds read old spaces.
- **Existing spaces** were created with `ftruncate`, so their placement is whatever ext4 chose. Their first start
  on a new build checks P (step 3). PASS starts as before. FAIL refuses, and the error names the offsets. The
  remedy is the one used for any refused directory: re-seed a standby (OD-13), or re-init and restore. Nothing is
  rewritten in place. The R640 spaces measured on 2026-12-23 would pass at 8 MiB [FACT-RUN]. How many other
  existing spaces fail is unknown: the lab's spaces are the only ones known to exist.
- **Existing XFS spaces fail (as built, PR 640).** All six XFS spaces made by the earlier init that were tested
  fail the check, so a node with such a space does not start after this change until it is re-seeded or
  re-initialized. The check decides for each space by its actual placement; other layouts were not tested. Duet found this, and
  the thread reproduced it on a 1 GiB XFS loop image with the earlier builds (main 550faf22) [FACT-RUN]:
  - Rust (`snc_rs_server`) spaces: 3 of 3 fail. The two slot-0 copies (`a`@0 and `b`@0) are 8,192 bytes apart, and in
    the space examined with `filefrag` the slot-`M` pair is 45,056 bytes apart.
  - C++ (`xengine write`) spaces: 3 of 3 fail, with slot-0 copies 8,192 or 40,960 bytes apart.
  - ext4 spaces made the same way: 6 of 6 pass.

  The cause: the earlier init made sparse files and then wrote the four slots. XFS allocated the written blocks
  close together (in the space examined, all four within 61 KiB), while ext4 spaced the two files about 8 MiB apart. The
  new init allocates both files in full before writing, so new XFS spaces pass. The remedy is a re-seed (OD-13)
  or a re-init and restore; nothing is rewritten in place. Owner decision, cody, 2026-12-24 05:31:04 UTC,
  answering the coordinator's question whether D-P4 stays now that this cost is visible: "Yeah, I'm going with
  your recommendation on the XFS situation." D-P4 stands.
- **Disk use** grows from about 32 KiB to 16 MiB + 32 KiB per space, because `fallocate` reserves the gaps. This
  is HYP for file systems that do not implement unwritten extents.
- **Both engines.** The C++ path (`init_superblock_files`) and the Rust path (`rust/src/space.rs`) change the same
  way, and the check is shared logic with one test vector set.
- **Seeds** create the superblock files through the same helper (`src/core/seed.cpp`), so a seeded standby gets
  the same allocation and check.

## 6. Trying to break it

| # | Attack | Outcome |
|---|---|---|
| B1 | One write covers `a`@1 and `b`@0 (the R640 shape), then crashes in any order | Each generation loses at most one copy. Crash during `G+1`: `G` keeps a copy and rule 4 restores the pair. A crash during rule 4 repeats rule 4. Safe [INF] |
| B2 | ext4 or XFS moves a slot's blocks after init (`e4defrag` or `xfs_fsr`, even while the node serves; offline `resize2fs` shrink) | The check observes placement only at init and at start. A move while the node serves voids that observation until the next start, whose check sees the new offsets and refuses if P broke (D-P4). The window until that start is a residual (as built: PR 640) |
| B3 | Copy-on-write file system (btrfs, or XFS after a reflink copy of the data directory) | Every overwrite may move the slot, so an init-time check proves nothing. A reflinked extent is flagged `SHARED` and fails the check. Plain btrfs would pass at init and drift later, so a file system other than ext4 or XFS is UNCHECKED (statfs `f_type`) and refuses without `--sb-placement unchecked` (D-P3). An XFS slot that a reflink made `SHARED` fails at the next start. A reflink made while the node serves voids the start-time observation until then, because the next superblock write may copy the slot elsewhere. Plain `cp` on XFS reflinks by default (coreutils 9). Shared extents stay a refusal, with no automatic unshare (Codex, PR 640) |
| B4 | Layers below the file system: LVM linear with several segments, md RAID, dm-thin, a VM disk image | `fe_physical` is relative to the file system's device, not the drive. Striping, thin provisioning or an image file can change distances below it. The check cannot see this. It stays a card item: Q1/Q2 qualify the stack, and the card should also require a partition or a single-segment linear map. Residual |
| B5 | SSD flash translation layer | LBA distance is not NAND distance. The fault model is a write that lands at the wrong LBA. NAND-level faults are outside it. Stated, not covered |
| B6 | A slot straddles two extents that are physically adjacent | The check is on the device byte range, not on the extent count, so it passes, correctly. The card's "inside one extent" wording would have failed it |
| B7 | `max_sectors_kb` above 4096 | P is computed with `M`, which assumes commands of at most 4 MiB. A larger command breaks the arithmetic, not the check. Stays a card item (Q1). The start line could add `max_sectors_kb` as a report. Not proposed, because it is a snapshot that can change later |
| B8 | Crash between `fallocate` and the first slot write, during the check, or after a refused check | No slot has been written, so no valid slot exists and init restarts (crash design rule 3). The retried init's check sees the same allocation and refuses again. A crash after generation 1 or 2 is synced, before the next start: that start's step 3 check runs before recovery writes or serves |
| B9 | `fallocate` refused | Falls back to `ftruncate`. The check still runs and decides |
| B10 | The check reads stale extent maps | `FIEMAP_FLAG_SYNC` syncs first. At init the files are fallocated and synced before the check. At start nothing has written to them since the last sync |
| B11 | Writing an `UNWRITTEN` extent moves it | ext4 and XFS convert unwritten extents in place: the write marks the existing blocks written [INF from the extent format; to verify in the build slice by `FIEMAP` before and after the init writes]. If a conversion did move a slot, the next start's check would see it |

## 7. Tests (for the build slice, if approved)

- A unit test of the P check over synthetic extent maps: pass, short distance, split slot, each refused flag, and a
  slot across two adjacent extents (B6). Shared vectors for C++ and Rust.
- Init on ext4 and XFS loop images in the hosted durability job: P passes and the files are allocated.
- An init with a forced short placement (a test hook feeding the check a short map) refuses and leaves no valid
  slot. A second start with the bad placement kept refuses again, and still writes no slot.
- A crash after generation 1 and 2 are synced, before any start check (crash point hook), then a start with a
  forced short placement: refused before recovery writes or serves. Superblock bytes unchanged.
- A space created by the old init (sparse) with a passing placement starts. With a forced failing one it refuses.
- `FIEMAP` before and after the init writes on ext4 and XFS: slot offsets unchanged (B11).
- tmpfs: PASS with the tmpfs note. A forced UNCHECKED refuses without `--sb-placement unchecked` and starts with it.
- Mutants: the distance compared with `>` M instead of `>=` M; a cross-generation pair checked instead of a
  same-generation one; the flag check removed; the init refusal removed; the start check moved after rule 4's restore.

## 8. Decisions for cody (after Codex and Duet review)

- **D-P1.** Requirement P (same-generation pairs at least `M` apart) replaces "every two slots".
- **D-P2.** Amend the R640 card's Q3 to P, versioned. Re-judge the 2026-12-23 evidence under it with no new run.
- **D-P3.** UNCHECKED refuses unless `--sb-placement unchecked` is given; tmpfs counts as PASS (section 4, step 4).
  Recommended.
- **D-P4.** FAIL refuses every start, existing spaces included (section 4, step 3; section 5). Recommended. The
  alternative, letting old spaces run on FAIL, would need durable evidence that a space is old rather than an
  interrupted new init (Codex, review at 3e199b46). The proposal does not add any.
- **Build go.** Option B in both engines, with the tests above.
