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
2. **Check P after the first two generations are written.** Init writes generation 1 to slot 1 and generation 2 to
   slot 0 in both files (crash design rule 2). Right after that, before the first start acts on anything, read
   both files' extent maps with `FIEMAP_FLAG_SYNC` and check:
   - each slot's 8 KiB maps to one contiguous device range;
   - no extent covering a slot is flagged `UNKNOWN`, `ENCODED`, `DATA_INLINE`, `NOT_ALIGNED`, `DELALLOC` or
     `SHARED`;
   - P holds for k = 0 and k = 1.
3. **On failure at init: refuse.** The error names both files, the four device offsets and the shortfall. Nothing
   has been acted on yet: no client has an answer and no WAL record exists. Retrying the init in another directory
   is the operator's choice.
4. **At every later start: check P again, and report, do not refuse.** The start prints one line with the four
   device offsets and PASS, FAIL or UNCHECKED. It does not refuse. A space whose placement fails after init has
   lost nothing: each generation still has two copies. Moving a superblock file is a new write path that this
   proposal does not add. Whether a later failure should refuse is decision D-P4.
5. **If `FIEMAP` is unsupported, report UNCHECKED.** That covers tmpfs, which the test suites use, and some
   network file systems. The node does not refuse. Whether a production profile should refuse UNCHECKED is
   decision D-P3.

Why `fallocate` helps [INF]: if each file is one contiguous device run of `2M` bytes, the two runs cannot overlap,
so `a`@k and `b`@k are at least `2M` apart, more than P needs. `fallocate` makes that the usual case. The check
makes it a verified one, and the refusal at init covers the case where it fails.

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
- **Existing spaces** were created with `ftruncate`, so their placement is whatever ext4 chose. They keep working.
  From the first start on a new build they report PASS, FAIL or UNCHECKED (step 4). Nothing is rewritten.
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
| B2 | ext4 moves a slot's blocks after init (`e4defrag`, offline `resize2fs` shrink) | The next start's check shows the new offsets and reports FAIL if P broke. Not refused (D-P4). Residual |
| B3 | Copy-on-write file system (btrfs, or XFS after a reflink copy of the data directory) | Every overwrite may move the slot, so an init-time check proves nothing. A reflinked extent is flagged `SHARED` and fails the check. Plain btrfs passes at init and drifts later. Proposal: a non-ext4, non-XFS file system reports UNCHECKED (statfs `f_type`). D-P3 decides whether to refuse |
| B4 | Layers below the file system: LVM linear with several segments, md RAID, dm-thin, a VM disk image | `fe_physical` is relative to the file system's device, not the drive. Striping, thin provisioning or an image file can change distances below it. The check cannot see this. It stays a card item: Q1/Q2 qualify the stack, and the card should also require a partition or a single-segment linear map. Residual |
| B5 | SSD flash translation layer | LBA distance is not NAND distance. The fault model is a write that lands at the wrong LBA. NAND-level faults are outside it. Stated, not covered |
| B6 | A slot straddles two extents that are physically adjacent | The check is on the device byte range, not on the extent count, so it passes, correctly. The card's "inside one extent" wording would have failed it |
| B7 | `max_sectors_kb` above 4096 | P is computed with `M`, which assumes commands of at most 4 MiB. A larger command breaks the arithmetic, not the check. Stays a card item (Q1). The start line could add `max_sectors_kb` as a report. Not proposed, because it is a snapshot that can change later |
| B8 | Crash between `fallocate` and the first slot write, or during the check | No valid slot exists, so init restarts (crash design rule 3). The check runs again on the retried init |
| B9 | `fallocate` refused | Falls back to `ftruncate`. The check still runs and decides |
| B10 | The check reads stale extent maps | `FIEMAP_FLAG_SYNC` syncs first. The slots are written with `O_DIRECT` and synced before the check |

## 7. Tests (for the build slice, if approved)

- A unit test of the P check over synthetic extent maps: pass, short distance, split slot, each refused flag, and a
  slot across two adjacent extents (B6). Shared vectors for C++ and Rust.
- Init on ext4 and XFS loop images in the hosted durability job: P passes and the files are allocated.
- An init with a forced short placement (a test hook feeding the check a short map) refuses, and leaves no valid
  slot.
- Start on a space created by the old init (sparse): reports, does not refuse.
- tmpfs: UNCHECKED, not refused.
- Mutants: the distance compared with `>` M instead of `>=` M; a cross-generation pair checked instead of a
  same-generation one; the flag check removed; the init refusal removed.

## 8. Decisions for cody (after Codex and Duet review)

- **D-P1.** Requirement P (same-generation pairs at least `M` apart) replaces "every two slots".
- **D-P2.** Amend the R640 card's Q3 to P, versioned. Re-judge the 2026-12-23 evidence under it with no new run.
- **D-P3.** Whether UNCHECKED (no `FIEMAP`, or a file system other than ext4 or XFS) refuses in production. The
  proposal reports only, because the test suites run on tmpfs.
- **D-P4.** Whether a FAIL at a later start refuses. The proposal reports only (section 4, step 4).
- **Build go.** Option B in both engines, with the tests above.
