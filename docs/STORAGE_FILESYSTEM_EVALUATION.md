# Should the file system carry SNC's integrity guarantees? ZFS, btrfs, dm-integrity, ext4/XFS

**Status: PROPOSED, discussion paper for Codex and Duet. Revision 3.** Revision 2 answered Codex's HOLD at `8a5b5126`
(PR #628 comment 8016242920); revision 3 answers Duet's FINDINGS at the same head (section 12). Research only. It authorizes no code, no new dependency,
no contract change and no R640 or VM run. **Owner decision 2026-12-24 02:50:08 UTC** (cody, "I'll go with your
recommendations on the 4 questions"): FS-1 yes, FS-2 research only, FS-3 yes, FS-4 defer
(`docs/handoff/STORAGE_FS_Owner_Decision.md`). No build or run follows from it.

Labels:
- **FACT-SNC**: read in this repository at `8e15cc0`, or on the named branch.
- **EXT**: read in another project's primary source; link given.
- **INF**: argued here, not tested.
- **HYP**: a guess that needs a measurement or a test.

## 1. Short answer

No file system closes SNC's main open durability hole on a single device, because the hole is structural: when the
newest acknowledged write is lost, nothing written after it survives to prove it existed. ZFS has a wider form of the
same hole in its own intent log: a break at *any* unclaimed log block hides every later block, not just the newest
(section 4.1). What ZFS does better than SNC can on ext4 is **detect a lost or misdirected write in blocks reachable
from the selected committed tree** (after a txg sync). **A mirror of two independent devices is a candidate under a
single-leg fault** for the log too, not a closed case (section 4.1, section 10).

Recommendation (section 8): keep ext4/XFS as the only qualified profile and keep D-02's own path (K2 gate 3, PY);
do not make SNC depend on any file system. Record a ZFS mirror as research only, a possible fallback for the
single-device residual if K2 fails gate 3; it would change the hardware premise (two drives) and must pass U-a, U-b,
FM-6 and FM-7 before any cost test. Do not use file-system snapshots as SNC checkpoints, backups or
standby seeds; borrow the idea instead.

## 2. What the repository already says

cody recalls discussing the file system with Codex at the start of the project. **I found no record of a decision
to use ZFS or btrfs as SNC's storage layer in the repository**: not in the first commits (2026-10-12), `AGENTS.md`,
`docs/handoff/`, the spec export, or the Duet research. If that conversation happened outside the repo, Codex may
have it; cody should ask. What the repo does record:

| When | Where | What was said |
|---|---|---|
| 2026-11-05, cody + Codex | `docs/handoff/SNC_Future_Architecture_Vision_v2.txt` 117-121 | "Borrow the ZFS philosophy: snapshot creation should be a cheap logical-root operation rather than copying the entire dataset synchronously." Also COW clones, pinning, PITR. **Borrow the idea, inside SNC**, not run on ZFS. |
| 2026-11-05 | `docs/FUTURE_ARCHITECTURE.md` 8, 54 | Vision authorizes nothing, "not snapshots, COW or branches". A checkpoint "is a full copy, not a cheap root". |
| 2026-11-07 | `docs/PILOT_PLAN.md` 332 | Benchmark scratch on btrfs, overlay, loop, network or FUSE refuses (device mapping unresolvable). |
| 2026-11-18 | `docs/AFR_001_STORAGE_COMPARISON.md` 26-27, 91-94, 255 | "File systems (ZFS, btrfs, ext4/jbd2) ... and dm-integrity were not researched." HYP: ZFS/btrfs detect a lost *child* write but fall back silently when the newest *root* is lost. Item U9 left ZFS/btrfs prior art open. **This paper closes U9 for file-system prior art only**; U9's unread issue pages stay open. |
| 2026-11-18 | `docs/AFR_001_D02_CRASH_DESIGN.md` 32, 168-175 | Premise: "no copy-on-write file system: btrfs and reflinked extents are not assumed." The four-slot superblock borrows OpenZFS's vdev-label write order. |
| 2026-11-18 | `docs/AFR_001_DURABILITY_CONTRACT.md` 314-315 | Supported: ext4 `data=ordered` or xfs. **Not supported, "by statement; not tested": btrfs and other copy-on-write file systems ... md, dm and multipath stacks.** |
| 2026-12-17 | `docs/AFR_R49_FIX_DESIGN.md` 78, 273 | R-49 fix shown on ext4 only; btrfs unsupported by the contract. |
| 2026-12-19 | Duet research A, lead 7 | ZFS "highest txg wins" is silent fallback; SNC's superblock carries authority facts whose regression is a safety bug, so ZFS is not prior art for R-23. |

So the standing position is: ZFS as a source of ideas (snapshots, label write order) yes; ZFS, btrfs or a dm stack
under SNC, explicitly unsupported. Nothing below contradicts that unless cody decides otherwise.

## 3. SNC's actual open storage items (the yardstick)

- **D-02 newest-tail loss (U-a/U-b).** Frames detect damage anywhere in the WAL except at the end. A lost or zeroed
  newest flush leaves a clean-looking end [FACT-SNC `docs/AFR_D02_END_OF_LOG_DESIGN.md` section 1]. Random probe,
  Rust core, dev VM, exploratory: main `f07da313` lost acknowledged deposits silently in 1,131 of 1,200 trials (600 of
  600 U-a, 531 of 600 U-b; the other 69 were intact), the K2 branch in 0 [FACT-SNC `docs/AFR_D02_K2_GATE2.md` on
  draft PR #612, `experiments/afr_d02_k2_probe/`]. Candidates: PY for in-sync pairs (direction only),
  K2 watermark and a spaced mirror for one copy (D02-3).
- **K2 cost.** One more synced 4 KiB write per flush. Dev VM dry run, exploratory: 0.79x throughput / 1.20x p99 at
  depth 1, 0.66x / 1.67x at depth 12, against limits 0.90x / 1.10x [FACT-SNC draft PR #612 body]. Gate 3 on the R640
  not yet run.
- **Spaced mirror.** Not ready for gate 1: "one fault cannot reach both copies" has no basis on one file system.
- **Misdirected, torn, lost writes elsewhere.** Frames, CRCs and the four-slot superblock cover these by hand.
- **Superblock placement.** PR #623 (`docs/AFR_D02_SB_PLACEMENT_DESIGN.md`, branch `claude/project-thread-cp68nk`):
  `fallocate` + `FIEMAP` check that same-generation copies are at least `M` apart on the device; UNCHECKED refuses
  unless `--sb-placement unchecked`.
- **R640 SSD power-loss protection unverified** (contract 318).
- **Checkpoints/recovery.** Checkpoints are immutable directories written with `RWF_DSYNC` chunks; seeds pin a
  checkpoint and the WAL from its start [FACT-SNC `include/snc/snc.h:571`, `docs/FUTURE_ARCHITECTURE.md` 54].
- **WAL I/O shape.** `O_DIRECT`, `fallocate`d 64 MiB segments, 4 KiB-aligned writes capped at 2 MiB, `RWF_DSYNC`
  through io_uring; VM flushes average about 12 KiB [FACT-SNC `src/core/storage.cpp:1004-1016`,
  `src/native/runtime.cpp:213`, `include/snc/snc.h:380`; #579 notes].

## 4. Candidates: what each detects, and why

### 4.1 OpenZFS

- **Mechanism [EXT].** Every block's checksum is kept in the block pointer that references it, so a block is checked
  against what its parent expected, not against itself ([OpenZFS checksums](https://openzfs.github.io/openzfs-docs/Basic%20Concepts/Data%20Storage/Checksums.html);
  [Zhang et al., FAST '10](https://research.cs.wisc.edu/wind/Publications/zfs-corruption-fast10.html): ZFS "is robust
  to a wide range of disk faults"). Repair needs redundancy: a mirror, RAID-Z or `copies` > 1.
- **Scope of detection.** The parent-checksum argument covers only blocks reachable from the selected committed
  tree, that is, data a txg sync has already written. A write acknowledged only through the intent log is not in
  that tree yet (next point).
- **Lost, misdirected writes in the committed tree: detected [INF from the mechanism].** Copy-on-write never
  overwrites a live block, so a lost write leaves old bytes where the parent expects new ones, and a misdirected
  write damages a block whose parent checksum no longer matches. Without redundancy the read returns an error,
  which SNC turns into a refusal: loud, not silent.
- **Torn writes: block-level only [INF].** Copy-on-write makes each ZFS block all-or-nothing. It gives no atomicity
  for one SNC flush that spans several blocks or records.
- **Writes acknowledged through the ZIL: a broken chain hides a whole suffix on one device [EXT + INF].**
  Synchronous writes are acknowledged once the ZFS Intent Log (ZIL) block is on disk. ZIL blocks form a chain; each
  block's expected checksum is derived from the previous block's, and the parse loop says "We stop when an invalid
  block is found" ([`module/zfs/zil.c`](https://github.com/openzfs/zfs/blob/master/module/zfs/zil.c) about lines
  492-525, `zil_parse`). At the first claim after a crash, `zil_claim` records the sequence numbers the parse reached
  as the claimed bounds (about 1269-1278), and `zil_check_log_chain` returns success on `ECKSUM` or `ENOENT` (about
  1353-1357). After a claim, a read error is logged with a warning but the parse still stops. So with two acknowledged
  log blocks A then B, not yet in a txg, an invalid A ends the chain before B even if B survived. That is wider than
  SNC's U-b, which concerns the end of the log. This is a source inference, not a reproduced SNC loss (Codex, HOLD
  item 1). The uberblock ring falls back to the highest valid txg in the same silent way (Duet lead 7).
- **On a two-way mirror: a candidate under a single-leg fault [INF].** If one leg's log block fails its checksum, ZFS
  can read the other leg's copy. That holds only if the log path itself is mirrored (an unmirrored SLOG excludes it),
  the mirror was healthy when the write was acknowledged, and the good copy persisted. Separate devices help against
  device-local faults, not a shared power cut, controller or software fault. Two drives without power-loss protection
  on one power cut lose the write together, so a mirror does not replace the PLP check. The same is true of K2: its
  watermark sits on the same device as the flush it protects, so a drive that drops its volatile cache can lose both
  [INF, Duet F-5]. **PLP, or the write cache off, is a precondition for every single-host candidate**, not a point
  against the mirror alone.
- **In-memory corruption: not covered** (FAST '10: "less resilient to memory corruption").

### 4.2 btrfs

- **Mechanism [EXT].** crc32c by default (xxhash, sha256, blake2b since 5.5); metadata checksums inline in the node
  header, data checksums in a separate checksum tree ([btrfs checksumming](https://btrfs.readthedocs.io/en/latest/Checksumming.html)).
  Metadata nodes carry the expected generation of children ("parent transid verify failed"), so lost child writes are
  detected [INF, as in the 2026-11-18 HYP].
- **Disqualifiers for SNC's WAL [EXT]:**
  - `O_DIRECT` writes to a checksummed file **fall back to buffered I/O in mainline 6.15** (the check "to avoid
    false data checksum mismatch" is in [`fs/btrfs/direct-io.c` at v6.15](https://raw.githubusercontent.com/torvalds/linux/v6.15/fs/btrfs/direct-io.c)
    and absent at v6.14; the btrfs docs say 6.14; stable backports not checked). The open still succeeds, so SNC
    cannot see it (section 6.1). SNC's contract needs `O_DIRECT` (contract 317).
  - The way around that, `nodatacow`: "*Nodatacow* implies *nodatasum*"
    ([mount options](https://btrfs.readthedocs.io/en/latest/ch-mount-options.html)). No checksums, so no reason to use
    btrfs.
  - RAID5/6 is "unstable" ([status](https://btrfs.readthedocs.io/en/latest/Status.html)). DUP and RAID1 are OK.
  - `FIEMAP` returns btrfs logical addresses, not device offsets (Qu Wenruo,
    [linux-btrfs 2018](https://lore.kernel.org/all/20181027154555.GH16768@wantstofly.org/T/)).
- **Newest tail:** btrfs's fsync log tree has the same structure as ZIL [HYP, not read]. No advantage over ZFS.

### 4.3 dm-integrity under ext4/XFS

- **Mechanism [EXT].** A per-sector integrity tag kept in a separate area of the same device
  ([kernel docs](https://docs.kernel.org/6.8/admin-guide/device-mapper/dm-integrity.html)). Journal mode: "either
  both data and tag or none of them are written", but it "degrades write throughput twice". Bitmap mode is faster,
  but "if data corruption happens when the machine crashes, it may not be detected". Mismatches return an I/O error.
- **What it detects [INF].** Bit rot and torn sectors: the tag no longer matches. **Not lost writes**: a write lost
  together with its tag leaves old data with its old, valid tag. The tag is about the sector itself, not about what
  a parent expected, so it is the weaker of the two mechanisms.
- **With LVM RAID1** (`lvcreate --type raid1 --raidintegrity y`), a mismatch on one leg is read from the other and
  rewritten ([lvmraid(7)](https://man7.org/linux/man-pages/man7/lvmraid.7.html)). That repairs corruption but still
  not a lost write on one leg, because md reads only one leg and the stale leg's tag is valid [INF].
- SNC's own CRCs and frames already detect corrupted WAL records, so standalone dm-integrity adds little.

### 4.4 Plain ext4/XFS (today)

Metadata checksums only; no data checksums. Every data-integrity property is SNC's own work: frames, CRCs, four
slots, K2. That is more work, but every guarantee is in code SNC tests, on both engines, on any supported device.

## 5. Mapping to SNC's items

| SNC item | ext4/XFS + SNC's checks | ZFS, one device | ZFS mirror | btrfs | dm-integrity |
|---|---|---|---|---|---|
| D-02 newest tail (U-a/U-b) | open; K2 or PY needed | **open**, and a broken middle ZIL block hides the whole suffix | candidate under a single-leg fault, unproven [INF] | open [HYP] | open |
| Lost write, not newest | frames refuse | detected (EIO) in the committed tree; not in the unclaimed ZIL | same, repaired from the other leg | detected [INF] | **not detected** |
| Misdirected write | frames, slot spacing (#623) | detected | detected + repaired | detected [INF] | detected if the tag survives [HYP] |
| Torn write | frames, torn tail rule | per ZFS block only; no SNC-flush atomicity | same | per block | journal mode only |
| Superblock rollback (R-23) | four slots | ZFS itself falls back silently | repaired from other leg | falls back | no help |
| PLP unverified | must measure | must measure | correlated risk stays | must measure | must measure |
| O_DIRECT WAL | yes | before 2.3 accepted and ignored; since 2.3 aligned requests bypass the ARC, unaligned parts "silently redirected through the ARC" | same | buffered fallback since 6.15 (mainline) | yes |

## 6. What the superblock placement check means on copy-on-write

PR #623's property P (same-generation copies at least `M` apart on the device) exists because ext4 overwrites in
place and a misdirected write can hit a fixed location. On ZFS or btrfs there is no fixed location: every rewrite of
a slot goes to a new block [INF]. The check is meaningless there, and the risk it guards against is covered instead
by parent checksums (detection; repair needs redundancy).

Concrete review note for #623 [EXT]: OpenZFS defines no `fiemap` handler (none in `zpl_file.c` or `zpl_inode.c`;
FIEMAP [PR #7545](https://github.com/openzfs/zfs/pull/7545) closed unmerged). The VFS answers `FS_IOC_FIEMAP` itself
and returns **`EOPNOTSUPP`** when `i_op->fiemap` is missing ([Linux v6.8 `fs/ioctl.c`](https://raw.githubusercontent.com/torvalds/linux/v6.8/fs/ioctl.c)
lines 207-208), so ZFS never sees the ioctl. Revision 1 said `ENOTTY`; that was wrong (Duet F-2). btrfs answers with
logical addresses (4.2). The design's statfs `f_type` gate already makes both UNCHECKED; the build should treat an
unsupported FIEMAP (`EOPNOTSUPP` or `ENOTTY`) as UNCHECKED rather than match a longer errno list, keep a real I/O
error fatal and never overridable as unsupported, and never read
btrfs or ZFS offsets as device offsets.

### 6.1 Nothing enforces FS-1 today (Duet F-1)

SNC never checks which file system it runs on [FACT-SNC: no `statfs` or `f_type` in `src/`, `include/`, `tools/`,
`rust/src/`]. When the file system refuses `O_DIRECT` with `EINVAL`, both engines reopen the WAL buffered with no log
(`src/core/storage.cpp:1004-1008` segments, `:1269` spares; `rust/src/wal.rs` 293, 420). The durability contract
already says so: "Today nothing enforces it" (`docs/AFR_001_DURABILITY_CONTRACT.md` 317;
`docs/AFR_001_DURABILITY_DECISIONS.md` k3).

On the two file systems in this paper it is worse, because the open does not fail [EXT]: OpenZFS before 2.3 accepts
`O_DIRECT` and ignores it ([Klara](https://klarasystems.com/articles/managing-cache-and-direct-io-for-databases-on-zfs/):
`direct=disabled` "is the same as what would happen in older versions of OpenZFS, before 2.3.0"), and btrfs from 6.15
buffers direct writes to checksummed files (4.2). There SNC's `wal_direct` gauge reads 1 while the file system
buffers [INF]. So section 8's "the guarantees are not claimed there" is only true on paper: SNC starts and serves with
no warning. Read, not run on ZFS or btrfs.

Registered as **AFR-R-54** in `docs/SNC_GUARANTEES.md`. The remedy is the contract's proposed gate (statfs `f_type`
is ext4 or xfs, else refuse unless the operator accepts the weaker guarantee by name; `EINVAL` at any WAL open is
fatal; a latched counter). An `EINVAL`-only check would miss ZFS and btrfs; the `f_type` check is the part that
catches them. That is engine code in both engines: proposed here, not built, and it needs cody's go (FS-1).

### 6.2 Preallocation

OpenZFS emulates `fallocate` mode 0 by checking free space and extending a sparse file, because "real
persistent reservation isn't possible due to COW and snapshots" (same file). SNC's preallocated WAL segments and
#623's allocation step reserve nothing on ZFS [EXT].

## 7. Costs, honestly

| Cost | ZFS | btrfs | dm-integrity |
|---|---|---|---|
| Write amplification | `O_DIRECT` and `logbias=throughput` writes go `WR_INDIRECT`: data block plus a ZIL record per sync; without SLOG, both on the same device (`zil_write_state`; `zfs_immediate_write_sz` = 32768) [EXT]. COW of 64 MiB segments in `recordsize` blocks: 12 KiB appends into 128 KiB records mean read-modify-write or ARC fallback [HYP] | COW plus checksum tree updates; DIO becomes buffered | journal mode 2x writes [EXT]; bitmap mode loses crash-time detection |
| Sync latency | ZIL write + cache flush per ack; SLOG helps on slow disks ([workload tuning](https://openzfs.readthedocs.io/en/latest/Performance%20and%20Tuning/Workload%20Tuning.html)) [EXT]; SNC numbers unknown [HYP] | unknown | journal write before data |
| Preallocation | emulated, reserves nothing [EXT] | prealloc extents, then COW [HYP] | n/a |
| io_uring | generic path; R-49's late-write analysis untested there [HYP] | untested | as ext4 [INF] |
| Memory | ARC default max = RAM − 1 GiB on Linux at master (`arc_default_max`, [arc_os.c](https://raw.githubusercontent.com/openzfs/zfs/master/module/os/linux/zfs/arc_os.c)); the workload guide still says half of memory, so it depends on the version [EXT]; competes with SNC's in-memory objects | page cache | small |
| Kernel and licence | out-of-tree, CDDL; supported kernel range per release (master: 4.18-7.3, [META](https://raw.githubusercontent.com/openzfs/zfs/master/META)); Canonical ships it as legal ([Ubuntu](https://ubuntu.com/blog/zfs-licensing-and-linux)), SFC calls binary distribution a GPL violation ([SFC](https://sfconservancy.org/blog/2016/feb/25/zfs-and-linux/)) [EXT] | in-tree | in-tree |
| Operations | pools, scrubs, ARC tuning, kernel upgrade coupling | balance, scrub | integritysetup, LVM |

**How established systems run [EXT]:**
- **OpenZFS's own tuning guide**: PostgreSQL `recordsize=32K`, `full_page_writes = off` "as ZFS will never commit a
  partial write" (and not if the config may be copied to a non-ZFS system); InnoDB `recordsize=16K`, `innodb_doublewrite=0`, `logbias=throughput` on data (workload tuning).
  PostgreSQL's own docs warn that `full_page_writes=off` "might lead to either unrecoverable data corruption, or
  silent data corruption", like turning off fsync ([PG docs](https://www.postgresql.org/docs/current/runtime-config-wal.html)).
  The two projects disagree; the database does not delegate that guarantee by default.
- **FoundationDB** recommends ext4: "Copy-on-write type filesystems (such as Btrfs) will likely have poor performance
  with FoundationDB" ([configuration](https://apple.github.io/foundationdb/configuration.html)).
- **ScyllaDB** "requires using the XFS filesystem, since it is the only Linux filesystem with good Asynchronous I/O
  support" ([KB](https://docs.scylladb.com/manual/stable/troubleshooting/error-messages/kb-fs-not-qualified-aio.html)).
- **etcd** says only "very sensitive to disk write latency", SSDs preferred
  ([hardware](https://etcd.io/docs/v3.5/op-guide/hardware/)).
- **TigerBeetle** assumes disks corrupt and misdirect I/O; all data is checksummed and hash-chained, repaired from
  other replicas, written with `O_DIRECT`, and "no file system is necessary"
  ([safety](https://docs.tigerbeetle.com/concepts/safety/)).

INF: the systems closest to SNC (log-structured, async I/O, latency-bound) either require ext4/XFS or bypass the file
system, and keep integrity in their own format. None we found relies on ZFS for correctness. SNC's current direction
matches TigerBeetle's.

## 8. Recommendation, and trying to break it

**One recommendation.** Keep ext4/XFS as SNC's only qualified profile and keep D-02 on its own path: K2 gate 3, then
PY. Do not add ZFS, btrfs or dm-integrity to the contract now. Keep a **ZFS two-way mirror on independent devices**
as research only, a possible single-copy candidate if K2 fails gate 3. It changes the hardware premise (two drives),
and like any D02-3 candidate it must cover U-a, U-b, FM-6 and FM-7 before cost matters
(`docs/AFR_D02_END_OF_LOG_DESIGN.md` section 9). Do not use file-system snapshots for
checkpoints, backups or seeds (below). Borrow the idea of a parent-held checksum if SNC ever needs detection beyond
frames.

**Why not ZFS now.** It does not close D-02 on one device (4.1). It would add an out-of-tree kernel module, a second
cache competing with SNC's memory, sync-write amplification and an untested io_uring path, to buy detection SNC
already has from frames. The one thing it might add, mirror repair of the log under a single-leg fault, needs two
devices the R640 lacks:
it has one data SSD and an HDD that must not be touched.

**Snapshots and send/receive.** A ZFS or btrfs snapshot of a data directory is meant to be a crash-consistent image
[INF]; this paper does not promise that SNC recovers from any snapshot. Restoring one in place, or seeding a standby
with `zfs receive`, copies or rolls back the node's superblock, lease and term state, which is whole-store rollback
and identity copy: out of contract today (AFR-G-02, AFR-R-19, AFR-R-34, `docs/AFR_SPACE_LINEAGE.md`,
`STORAGE_COMPARISON` U8). In-place rollback and a clone started as a peer stay unsupported. An isolated, read-only
copy for forensics is useful. A future backup transport would need a complete recovery set, a lineage-aware restore
and explicit authority handling (Codex, Q6). SNC's checkpoint plus seed protocol stays the unit.

**Attempts to disprove it:**
1. *"If K2 fails gate 3, D-02 single copy stays open while a ZFS mirror might cover it."* Possibly, under a
   single-leg fault only; that is why the mirror stays recorded as research, not dropped. But the dev VM numbers for K2 are exploratory; gate 3 decides.
2. *"ZFS detects lost non-tail writes on a single device, which frames cannot."* Only in the committed tree. Frames
   refuse a lost middle flush (`acknowledged WAL records missing`, cross-engine test #597) [FACT-SNC]. A stale but
   self-consistent checkpoint record is a gap ZFS would catch once committed and ext4 would not [INF]. Codex's answer
   to Q4 (section 12) makes this a separate checkpoint investigation; no loss is claimed yet.
3. *"The mirror's independence is illusory under a shared power cut."* Agreed (4.1), and the same holds for K2 (Duet
   F-5). A mirror covers device bugs on one leg, not PLP; the PLP measurement is a precondition for every single-host
   candidate.
4. *"Requiring ext4/XFS is unfriendly to users who run ZFS."* An operator could run SNC on ZFS outside the contract
   only by naming the weaker guarantee, once the gate in 6.1 exists. Today SNC does not refuse or warn at all
   (AFR-R-54). ScyllaDB refuses a non-XFS data directory at startup.

## 9. Questions for Codex and Duet (please answer or break)

Codex answered all seven at revision 1 (section 12). They stay open for Duet.

- **Q1.** Is the ZIL-tail argument in 4.1 right: a lost newest ZIL block on a single vdev ends replay silently, and
  on a two-way mirror the other leg is read? Find a ZFS mechanism (txg sync, claim, `zil_check_log_chain`) that
  detects it on one device, if one exists.
- **Q2.** Does a ZFS mirror actually satisfy D02-3's "independent failure boundary" better than K2, given that
  same-model drives share the PLP failure mode?
- **Q3.** Is there a dm-integrity configuration that detects a lost write (stale data with a valid tag)? If not, is
  dm-integrity worth any profile at all?
- **Q4.** Does SNC detect a lost write to a checkpoint file (old, valid-CRC bytes at the right offset), or only
  corruption? If not, is that a new AFR-R item, independent of this paper?
- **Q5.** #623: agree that the build must treat any FIEMAP failure (ZFS: `EOPNOTSUPP`) as unsupported and must never read btrfs/ZFS
  offsets as device offsets?
- **Q6.** Is there any safe use of a file-system snapshot under SNC's lineage rules, or should the contract say
  plainly that restoring one is out of contract, as for witnesses?
- **Q7.** Find a database or log system that relies on ZFS or btrfs for correctness (not tuning) and documents it.

## 10. A bounded measurement, if ever warranted (NOT to be run)

Only if K2 fails R640 gate 3 and cody approves. Correctness first, as D02-3 requires; performance only after it passes,
and judged separately.
- **Hardware:** two identical SSDs on one host, the log on the mirrored pool (no unmirrored SLOG). The R640 has one
  data SSD, so this needs a second drive or a cloud VM with two local NVMe disks; a VM result is exploratory.
- **Correctness (gate 2 shape):** a client that records the exact acknowledgement history; a crash before the txg
  sync; a cold `zpool import`; SNC recovery compared against that history. Faults on one leg: U-a and U-b (newest
  flushes lost), FM-6 (misdirected write), FM-7 (lost directory operation), and the broken middle chain (an earlier
  acknowledged log block invalid, a later one intact). One-leg `drop_writes` alone does not qualify the profile. Then
  the same faults on both legs, to record the correlated limit.
- **Cost (gate 3 shape), only if correctness passes:** ext4 on one device against the ZFS mirror (`ashift=12`,
  `recordsize` 16K and 128K, `logbias=latency`, OpenZFS ≥ 2.3 for `O_DIRECT`), with the frozen `bench/k2_cost.py`
  shape: durable deposits, depth 1 and 12, 7 reps, the same 0.90x / 1.10x limits.
- **Budget:** about one to two machine-days; no code in SNC beyond a profile check.

## 11. Decisions for cody, in plain words

Codex's answers are noted after each item (section 12). A Codex recommendation alone records nothing.

- **FS-1.** Keep ext4/XFS as the only supported file systems, and keep ZFS, btrfs and dm stacks "not supported" in
  the contract. *Recommended: yes. Codex: yes. Duet: yes, with the 6.1 gate.* The gate itself (AFR-R-54) is engine
  code and needs a separate go.
- **FS-2.** Keep "ZFS mirror on two independent devices" as research only: a possible D02-3 single-copy candidate if
  K2 fails gate 3, with the section 10 correctness order. *Recommended: yes, research only.* No run without your
  separate go. **The reviewers differ:** Duet says yes to recording it as a candidate; Codex says research only, not
  a candidate yet, because two drives change the hardware premise and nothing has shown it covers U-a, U-b, FM-6 and
  FM-7. In practice both stop short of any run; the difference is whether D02-3 lists it now or only after research.
- **FS-3.** State in the contract that in-place rollback to a file-system or VM snapshot, and a clone started as a
  peer, are out of contract; SNC's own checkpoints stay the snapshot primitive (the 2026-11-05 vision's "borrow the
  ZFS philosophy"). *Recommended: yes. Codex: yes. Duet: yes.*
- **FS-4.** Drop btrfs and standalone dm-integrity from further consideration. *Recommended: defer.* **The reviewers
  differ:** Duet says yes (drop them: btrfs buffers `O_DIRECT`, dm-integrity cannot see a lost write); Codex says
  defer this decision. Nothing is built for either way, so deferring costs nothing; dropping saves a later re-read.

Nothing is built or run from this paper without your yes.

## 12. Review record

**Codex, HOLD at `8a5b5126`** (PR #628 comment 8016242920, relayed by cody). Supports keeping ext4/XFS and continuing
K2. Two corrections, both applied in revision 2:
1. Limit parent-checksum claims to the selected committed tree; for writes acknowledged only through the unclaimed
   ZIL, an invalid earlier block hides a later one that survived; distinguish the first claim from errors after it;
   copy-on-write gives no whole-SNC-flush atomicity. Applied in sections 1, 4.1, 5 and 8, checked against `zil.c`
   at master (parse loop, claim bounds, `ECKSUM` accepted).
2. "Closed" becomes "candidate under a single-leg fault", with the conditions (mirrored log path, healthy mirror,
   persisted good copy); two drives change the hardware premise; D02-3 needs U-a, U-b, FM-6 and FM-7 before cost; the
   measurement adds the broken middle chain, a known acknowledgement history, a crash before txg sync and a cold
   import; performance separate. Applied in sections 1, 4.1, 5, 8 and 10.

Codex's answers to the questions:
- **Q1** answered by item 1 above.
- **Q2** answered by item 2 above.
- **Q3** No standalone freshness witness for an old matching data/tag pair found in dm-integrity. Defer for D-02.
- **Q4** Open a separate checkpoint investigation. C++ checks the part header's identity and sequence and each IMAGE
  record, and compares counts, but an older valid same-length IMAGE of the same object under the current header is
  not distinguishable by those checks alone; a whole stale part with an old header is refused. Proposed test: two
  generations with a changed same-size value and no later WAL update, header and count preserved; recovered value or
  explicit refusal in both engines. Physical reachability is a separate question. No confirmed loss.
- **Q5** Yes: unsupported FIEMAP, including `ENOTTY`, is UNCHECKED; keep the file-system gate; tell real I/O errors
  apart.
- **Q6** In-place rollback and clone-as-peer stay unsupported; a read-only forensic copy is useful; a future backup
  transport needs a complete recovery set, lineage-aware restore and explicit authority handling. Applied in
  section 8.
- **Q7** A PostgreSQL list discussion proposes relying on ZFS for torn-page protection
  ([pgsql thread](https://www.postgresql.org/message-id/367d01a7-90bb-9b70-4cda-248e81cc475c%40cosium.com)); no
  upstream guarantee found for acknowledged-tail recovery.

Codex on the decisions: FS-1 and FS-3 yes; FS-2 research only; FS-4 defer. No run, dependency or contract change
authorized.

**Duet, FINDINGS at `8a5b5126`** (Duet commit `10e4b90`, `experiments/duet_review_r41_r45_fixes/REVIEW_PR628_8a5b5126.md`
on branch `investigations/duet/review-r41-r45-fixes`). Each checked against revision 2 and applied in revision 3:
- **F-1** No enforcement of FS-1; `EINVAL` silently reopens buffered. Confirmed by reading both engines; on ZFS
  before 2.3 and btrfs 6.15+ the open does not even fail. New section 6.1, registered as AFR-R-54 (gate proposed,
  not built).
- **F-2** ZFS FIEMAP is `EOPNOTSUPP` from the VFS, not `ENOTTY`. Confirmed in Linux v6.8 `fs/ioctl.c`. Section 6
  fixed; any FIEMAP failure is UNCHECKED.
- **F-3** btrfs buffered fallback is mainline 6.15, not 6.14. Confirmed: the check is in `fs/btrfs/direct-io.c` at
  v6.15 and absent at v6.14. Fixed in 4.2 and section 5.
- **F-4** "24 silent losses in 1,200 trials" had no source in the repository. Replaced with the probe recorded in
  `docs/AFR_D02_K2_GATE2.md` (#612): 1,131 of 1,200 on main, 0 on K2. The 24-of-1,200 figure came from an earlier
  probe that was reported in project notes but never committed; it is withdrawn here.
- **F-5** A shared power cut defeats K2 too; PLP is a precondition for every single-host candidate. Applied in 4.1
  and section 8.
- **Q4** Duet and Codex agree it is a separate checkpoint investigation; it now runs as AFR-R-53
  (`docs/AFR_CKPT_STALE_IMAGE.md`, branch `claude/project-thread-frkul7`).
- Decisions: Duet FS-1 yes with the gate, FS-2 yes, FS-3 yes, FS-4 yes. Differences from Codex are set out under
  FS-2 and FS-4 in section 11.

Rechecked for revision 3 against the primary sources: the btrfs and FIEMAP facts above; the OpenZFS tuning-guide,
btrfs mount-option and FoundationDB quotes (now verbatim); `O_DIRECT` before OpenZFS 2.3; the ARC default (master
only); the K2 probe counts.

