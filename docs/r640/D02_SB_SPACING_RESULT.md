# R640 D02-SB-SPACING: result

**Verdict: UNQUALIFIED.** Q3 failed in all 5 spaces. Q1 and Q2 passed. The criteria are the card's
(`docs/r640/D02_SB_SPACING.md`), fixed before the run and applied here unchanged.

Labels: FACT-RUN (read from the evidence files), INF (inferred, not measured).

## Run

| Item | Value |
|---|---|
| Evidence | branch `r640-d02-sb-spacing`, commit `32099df7`, `bench/results/r640-d02-sb-spacing/` |
| Engine commit | `c47bb378` (main, includes the card fix #618) |
| Kernel | 6.8.0-155-generic |
| File system | ext4 on `sda1`, mounted at `/srv/snc-data` |
| Date | 2026-12-23, pushed 23:06 UTC |

SHA-256 of the evidence files, as pushed:

```
c0322368d2350a95b75da36d342364f32e17e6a110e449539c645ddd502cb3d9  commit.txt
d42966c0f973655d42574819054631aa220c649203a39e89985d8d5a13441a49  controller.txt
023b018317b715e3259f7e1a377327d967439585d71412bdb1a90aafd05adb4e  kernel.txt
37be858ed8131a12f2b7eae453c653e409564f357ca52ce8cbe5705c3d1dab94  lsblk.txt
831216b40802cb8c2f0dbee6004cec9162d1fa88c72b71392e416cfb8eec8e4c  placement.txt
e0926e4bf6440bf57d0280940d5f41cff8f389c345baf7f07dd4d965b59dd454  queue.txt
```

The R640 session's printed verdict is not among the pushed files. The verdict above is from re-running the card's
step 3 check on `placement.txt` here, and reading steps 1 and 2 from the other files.

## Criteria

**Q1 PASS [FACT-RUN].** The stack is `sda1` on `sda`. Both have `max_sectors_kb` 128 (`max_hw_sectors_kb` 16383),
which is at most 4096.

**Q2 PASS [FACT-RUN].** The kernel sees the drive itself: `sda` is model `ARFX3840S5xnFTRI`, vendor SAMSUNG,
transport `sas`. The controller is an LSI SAS3008 HBA (`18:00.0`), not a PERC virtual disk. Logical sector 512 B,
physical sector 4 KiB, `minimum_io_size` 8192, write cache write back, scheduler mq-deadline.

**Q3 FAIL [FACT-RUN].** In every space, each slot lies inside one extent, and the slots inside each file are exactly
`M` = 4,202,496 bytes apart. The failure is between the files. Device byte offsets in space 1, relative to `sda1`:

| Slot | Device offset | Distance from previous |
|---|---|---|
| `superblock.a` @ 0 | 117,490,843,648 | |
| `superblock.a` @ M | 117,495,046,144 | 4,202,496 (= M) |
| `superblock.b` @ 0 | 117,499,232,256 | **4,186,112 (M − 16,384)** |
| `superblock.b` @ M | 117,503,434,752 | 4,202,496 (= M) |

Spaces 2 to 5 have the same shape at other base offsets: `superblock.b` starts 8,388,608 bytes (8 MiB) after
`superblock.a`, while each file is 8,404,992 bytes long, so `b`'s first slot lands 16 KiB short of `M` after `a`'s
second slot. Every file shows two extents whose physical offsets follow the logical offsets (`filefrag` reports
"1 extent found").

## What the result means

These points are inference, not measured. They go to the design proposal
(`docs/AFR_D02_SB_PLACEMENT_DESIGN.md`) for review and do not change the verdict.

- **The short distance is between slots of different generations [INF].** Generation `g` goes to slot `g mod 2` of
  both files. The short distance is between `a`@M (slot 1) and `b`@0 (slot 0). The two copies of the same
  generation are `a`@0 and `b`@0, and `a`@M and `b`@M. Those pairs are 8,388,608 bytes apart in all 5 spaces,
  which is more than `M`.
- **Exposure on this host [INF].** With `max_sectors_kb` 128, the kernel sends no command larger than 128 KiB to
  `sda`. A misdirected command would need to be about 4.18 MB long to reach both short-distance slots.
- **Placement is ext4's choice [INF].** The init path sizes the files with `ftruncate` and allocates blocks only at
  the first write to each slot. Nothing in SNC chooses the 8 MiB offset between the files. Another file system
  state could place the two copies of one generation closer together than `M`. Five fresh spaces on one empty
  file system say nothing about that case.

## Amendment 1: re-judged under the amended Q3 (2026-12-24, owner decision D-P2)

The verdict above, UNQUALIFIED under the card as run, stays on record. This amendment re-judges the same evidence
(`32099df7`, same hashes) under the card's Amendment 1. No new run was made.

**Amended Q3: PASS [FACT-RUN].** In all 5 spaces, each slot lies inside one extent, so its 8 KiB is one contiguous
device range. In every space, `a`@0 to `b`@0 and `a`@M to `b`@M are each 8,388,608 bytes apart, which is at least
`M`.

**Verdict under the amended card: QUALIFIED.** Q1, Q2 and the amended Q3 all pass. This covers the stack measured
and five fresh spaces on 2026-12-23. It does not say where ext4 will place a future space. That is what the
start-time placement check (`docs/AFR_D02_SB_PLACEMENT_DESIGN.md` section 4) is for.

**How this verdict came about.** The criterion changed after the result was known. Q3 was amended after this
evidence was judged UNQUALIFIED, and QUALIFIED comes only from the amended Q3. The reason for the amendment is a
reasoning argument, not a test. Recovery needs one intact copy of a generation, so only that generation's two copies
must not both be in reach of one damaging write. The distance between copies of different generations then does not
matter (design section 2). No run has shown that argument to hold or to fail.
