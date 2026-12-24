# Should the file system carry SNC's integrity guarantees? ZFS, btrfs, dm-integrity, ext4/XFS

**Status: PROPOSED, discussion paper for Codex and Duet.** Research only. It authorizes no code, no new dependency,
no contract change and no R640 or VM run. The decision stays with cody (section 9).

Labels:
- **FACT-SNC**: read in this repository at `8e15cc0`, or on the named branch.
- **EXT**: read in another project's primary source; link given.
- **INF**: argued here, not tested.
- **HYP**: a guess that needs a measurement or a test.

## 1. Short answer

No file system closes SNC's main open durability hole on a single device, because the hole is structural: when the
newest acknowledged write is lost, nothing written after it survives to prove it existed. ZFS has the same hole in
its own intent log (section 4.1). What ZFS does better than SNC can on ext4 is **detect a lost or misdirected write
anywhere except the newest tail**, and, **on a mirror of two independent devices, repair the newest tail too**.

Recommendation (section 8): keep ext4/XFS as the only qualified profile and keep D-02's own path (K2 gate 3, PY);
do not make SNC depend on any file system. Record a ZFS mirror as a named fallback candidate for the single-device
residual, to be measured only if K2 fails gate 3. Do not use file-system snapshots as SNC checkpoints, backups or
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
| 2026-11-18 | `docs/AFR_001_STORAGE_COMPARISON.md` 26-27, 91-94, 255 | "File systems (ZFS, btrfs, ext4/jbd2) ... and dm-integrity were not researched." HYP: ZFS/btrfs detect a lost *child* write but fall back silently when the newest *root* is lost. Item U9 left ZFS/btrfs prior art open. **This paper closes U9.** |
| 2026-11-18 | `docs/AFR_001_D02_CRASH_DESIGN.md` 32, 168-175 | Premise: "no copy-on-write file system: btrfs and reflinked extents are not assumed." The four-slot superblock borrows OpenZFS's vdev-label write order. |
| 2026-11-18 | `docs/AFR_001_DURABILITY_CONTRACT.md` 314-315 | Supported: ext4 `data=ordered` or xfs. **Not supported, "by statement; not tested": btrfs and other copy-on-write file systems ... md, dm and multipath stacks.** |
| 2026-12-17 | `docs/AFR_R49_FIX_DESIGN.md` 78, 273 | R-49 fix shown on ext4 only; btrfs unsupported by the contract. |
| 2026-12-19 | Duet research A, lead 7 | ZFS "highest txg wins" is silent fallback; SNC's superblock carries authority facts whose regression is a safety bug, so ZFS is not prior art for R-23. |

So the standing position is: ZFS as a source of ideas (snapshots, label write order) yes; ZFS, btrfs or a dm stack
under SNC, explicitly unsupported. Nothing below contradicts that unless cody decides otherwise.

## 3. SNC's actual open storage items (the yardstick)

- **D-02 newest-tail loss (U-a/U-b).** Frames detect damage anywhere in the WAL except at the end. A lost or zeroed
  newest flush leaves a clean-looking end. Probe on main after slice 4: 24 silent losses in 1,200 trials, all U-b
  [FACT-SNC `docs/AFR_D02_END_OF_LOG_DESIGN.md` 1; afr-d02 notes]. Candidates: PY for in-sync pairs (direction only),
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
- **Lost, misdirected, torn writes below the root: detected [INF from the mechanism].** Copy-on-write never
  overwrites a live block, so a lost write leaves old bytes where the parent expects new ones, and a misdirected
  write damages a block whose parent checksum no longer matches. Without redundancy the read returns an error,
  which SNC turns into a refusal: loud, not silent.
- **Newest tail: NOT detected on one device [EXT + INF].** Synchronous writes are acknowledged once the ZFS Intent
  Log (ZIL) block is on disk. ZIL blocks form a chain; each block's expected checksum is derived from the previous
  block's, and on replay "we stop when an invalid block is found"; `zil_check_log_chain` treats `ECKSUM` as success
  ([`module/zfs/zil.c`](https://raw.githubusercontent.com/openzfs/zfs/master/module/zfs/zil.c), `zil_parse`,
  `zil_read_log_block`). A lost newest ZIL block therefore ends the chain silently: exactly SNC's U-b, one layer down.
  The uberblock ring falls back to the highest valid txg the same way (Duet lead 7).
- **Newest tail on a two-way mirror: detected and repaired [INF].** If one side lost the newest ZIL block, its
  checksum fails and the mirror reads the other side. This is the only configuration in this paper that closes
  U-a/U-b locally. **It fails when both devices lose the write together**, for example two drives without power-loss
  protection on the same power cut. Same-model mirrors make that correlated, so a mirror does not replace the PLP
  check.
- **In-memory corruption: not covered** (FAST '10: "less resilient to memory corruption").

### 4.2 btrfs

- **Mechanism [EXT].** crc32c by default (xxhash, sha256, blake2b since 5.5); metadata checksums inline in the node
  header, data checksums in a separate checksum tree ([btrfs checksumming](https://btrfs.readthedocs.io/en/latest/Checksumming.html)).
  Metadata nodes carry the expected generation of children ("parent transid verify failed"), so lost child writes are
  detected [INF, as in the 2026-11-18 HYP].
- **Disqualifiers for SNC's WAL [EXT]:**
  - `O_DIRECT` writes to a checksummed file **fall back to buffered I/O since 6.14** (same page; patch by Qu Wenruo,
    "false data checksum mismatch problem caused by direct IOs"). SNC's contract needs `O_DIRECT` (contract 317).
  - The way around that, `nodatacow`, "also turns on nodatasum" ([mount options](https://btrfs.readthedocs.io/en/latest/ch-mount-options.html)):
    no checksums, so no reason to use btrfs.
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
| D-02 newest tail (U-a/U-b) | open; K2 or PY needed | **open** (ZIL tail) | **closed** unless both legs lose it [INF] | open [HYP] | open |
| Lost write, not newest | frames refuse | detected (EIO) | detected + repaired | detected [INF] | **not detected** |
| Misdirected write | frames, slot spacing (#623) | detected | detected + repaired | detected [INF] | detected if the tag survives [HYP] |
| Torn write | frames, torn tail rule | COW: never partial | same | COW | journal mode only |
| Superblock rollback (R-23) | four slots | ZFS itself falls back silently | repaired from other leg | falls back | no help |
| PLP unverified | must measure | must measure | correlated risk stays | must measure | must measure |
| O_DIRECT WAL | yes | since 2.3; unaligned parts "silently redirected through the ARC" | same | buffered fallback since 6.14 | yes |

## 6. What the superblock placement check means on copy-on-write

PR #623's property P (same-generation copies at least `M` apart on the device) exists because ext4 overwrites in
place and a misdirected write can hit a fixed location. On ZFS or btrfs there is no fixed location: every rewrite of
a slot goes to a new block [INF]. The check is meaningless there, and the risk it guards against is covered instead
by parent checksums (detection; repair needs redundancy).

Concrete review note for #623 [EXT + INF]: OpenZFS has no `FIEMAP` handler, so the ioctl falls to the default case
and returns **`ENOTTY`**, not `EOPNOTSUPP` ([`zpl_file.c`](https://raw.githubusercontent.com/openzfs/zfs/master/module/os/linux/zfs/zpl_file.c);
FIEMAP [PR #7545](https://github.com/openzfs/zfs/pull/7545) closed unmerged). btrfs answers with logical addresses
(4.2). The design's statfs `f_type` gate already makes both UNCHECKED; the build should treat `ENOTTY` like
`EOPNOTSUPP` and must never read btrfs or ZFS offsets as device offsets.

Also: OpenZFS emulates `fallocate` mode 0 by checking free space and extending a sparse file, because "real
persistent reservation isn't possible due to COW and snapshots" (same file). SNC's preallocated WAL segments and
#623's allocation step reserve nothing on ZFS [EXT].

## 7. Costs, honestly

| Cost | ZFS | btrfs | dm-integrity |
|---|---|---|---|
| Write amplification | `O_DIRECT` and `logbias=throughput` writes go `WR_INDIRECT`: data block plus a ZIL record per sync; without SLOG, both on the same device (`zil_write_state`; `zfs_immediate_write_sz` = 32768) [EXT]. COW of 64 MiB segments in `recordsize` blocks: 12 KiB appends into 128 KiB records mean read-modify-write or ARC fallback [HYP] | COW plus checksum tree updates; DIO becomes buffered | journal mode 2x writes [EXT]; bitmap mode loses crash-time detection |
| Sync latency | ZIL write + cache flush per ack; SLOG helps on slow disks ([workload tuning](https://openzfs.readthedocs.io/en/latest/Performance%20and%20Tuning/Workload%20Tuning.html)) [EXT]; SNC numbers unknown [HYP] | unknown | journal write before data |
| Preallocation | emulated, reserves nothing [EXT] | prealloc extents, then COW [HYP] | n/a |
| io_uring | generic path; R-49's late-write analysis untested there [HYP] | untested | as ext4 [INF] |
| Memory | ARC default max = RAM − 1 GiB on Linux (`arc_default_max`, [arc_os.c](https://raw.githubusercontent.com/openzfs/zfs/master/module/os/linux/zfs/arc_os.c)) [EXT]; competes with SNC's in-memory objects | page cache | small |
| Kernel and licence | out-of-tree, CDDL; supported kernel range per release (master: 4.18-7.3, [META](https://raw.githubusercontent.com/openzfs/zfs/master/META)); Canonical ships it as legal ([Ubuntu](https://ubuntu.com/blog/zfs-licensing-and-linux)), SFC calls binary distribution a GPL violation ([SFC](https://sfconservancy.org/blog/2016/feb/25/zfs-and-linux/)) [EXT] | in-tree | in-tree |
| Operations | pools, scrubs, ARC tuning, kernel upgrade coupling | balance, scrub | integritysetup, LVM |

**How established systems run [EXT]:**
- **OpenZFS's own tuning guide**: PostgreSQL `recordsize=32K`, `full_page_writes=off` "since ZFS never commits a
  partial write"; InnoDB `recordsize=16K`, `innodb_doublewrite=0`, `logbias=throughput` on data (workload tuning).
  PostgreSQL's own docs warn that `full_page_writes=off` "might lead to either unrecoverable data corruption, or
  silent data corruption", like turning off fsync ([PG docs](https://www.postgresql.org/docs/current/runtime-config-wal.html)).
  The two projects disagree; the database does not delegate that guarantee by default.
- **FoundationDB** recommends ext4; copy-on-write file systems "such as Btrfs will likely perform poorly"
  ([configuration](https://apple.github.io/foundationdb/configuration.html)).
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
PY. Do not add ZFS, btrfs or dm-integrity to the contract now. Record a **ZFS two-way mirror on independent devices**
as a third single-copy candidate in D02-3, entering only if K2 fails gate 3. Do not use file-system snapshots for
checkpoints, backups or seeds (below). Borrow the idea of a parent-held checksum if SNC ever needs detection beyond
frames.

**Why not ZFS now.** It does not close D-02 on one device (4.1). It would add an out-of-tree kernel module, a second
cache competing with SNC's memory, sync-write amplification and an untested io_uring path, to buy detection SNC
already has from frames. The one thing it adds, mirror repair of the newest tail, needs two devices the R640 lacks:
it has one data SSD and an HDD that must not be touched.

**Snapshots and send/receive.** A ZFS or btrfs snapshot of a data directory is a crash-consistent image, which SNC
can recover from [INF]. Restoring it in place, or seeding a standby with `zfs receive`, copies or rolls back the node's
superblock, lease and term state, which is whole-store rollback and identity copy: out of contract today (AFR-G-02,
AFR-R-19, AFR-R-34, `docs/AFR_SPACE_LINEAGE.md`, `STORAGE_COMPARISON` U8). SNC's checkpoint plus seed protocol must stay
the unit, because it runs on any file system and carries the lineage checks. A file-system snapshot is acceptable
only as an operator's cold backup whose restore goes through SNC's declared procedures, which do not exist yet.

**Attempts to disprove it:**
1. *"If K2 fails gate 3, D-02 single copy stays open while ZFS mirror would close it."* True; that is why the mirror
   is recorded as the fallback, not dropped. But the dev VM numbers for K2 are exploratory; gate 3 decides.
2. *"ZFS detects lost non-tail writes on a single device, which frames cannot."* Frames refuse a lost middle flush
   (`acknowledged WAL records missing`, cross-engine test #597) [FACT-SNC]. Checkpoint files and superblock slots
   rely on CRCs and four slots; a stale but self-consistent checkpoint file is a gap ZFS would catch and ext4 would
   not [INF]. **Unresolved:** whether SNC's checkpoint read path detects a lost checkpoint write. Question Q4.
3. *"The mirror's independence is illusory under a shared power cut."* Agreed (4.1). A mirror covers device bugs on
   one leg, not PLP; the PLP measurement stays necessary either way.
4. *"Requiring ext4/XFS is unfriendly to users who run ZFS."* An operator can still run SNC on ZFS outside the
   contract; the guarantees are not claimed there. Same as ScyllaDB's XFS rule.

## 9. Questions for Codex and Duet (please answer or break)

- **Q1.** Is the ZIL-tail argument in 4.1 right: a lost newest ZIL block on a single vdev ends replay silently, and
  on a two-way mirror the other leg is read? Find a ZFS mechanism (txg sync, claim, `zil_check_log_chain`) that
  detects it on one device, if one exists.
- **Q2.** Does a ZFS mirror actually satisfy D02-3's "independent failure boundary" better than K2, given that
  same-model drives share the PLP failure mode?
- **Q3.** Is there a dm-integrity configuration that detects a lost write (stale data with a valid tag)? If not, is
  dm-integrity worth any profile at all?
- **Q4.** Does SNC detect a lost write to a checkpoint file (old, valid-CRC bytes at the right offset), or only
  corruption? If not, is that a new AFR-R item, independent of this paper?
- **Q5.** #623: agree that the build must treat `ENOTTY` from FIEMAP as unsupported and must never read btrfs/ZFS
  offsets as device offsets?
- **Q6.** Is there any safe use of a file-system snapshot under SNC's lineage rules, or should the contract say
  plainly that restoring one is out of contract, as for witnesses?
- **Q7.** Find a database or log system that relies on ZFS or btrfs for correctness (not tuning) and documents it.

## 10. A bounded measurement, if ever warranted (NOT to be run)

Only if K2 fails R640 gate 3 and cody approves:
- **Hardware:** two identical SSDs on one host (the R640 has one data SSD, so this needs a second drive or a cloud VM
  with two local NVMe disks; a VM result is exploratory).
- **Arms:** ext4 on one device (baseline), ZFS mirror (`ashift=12`, `recordsize` 16K and 128K, `logbias=latency`,
  OpenZFS ≥ 2.3 for `O_DIRECT`), each with the frozen `bench/k2_cost.py` shape: net_bench durable deposits, depth 1
  and 12, 7 reps, the same 0.90x / 1.10x limits.
- **Correctness:** dm-flakey `drop_writes` (or dm-log-writes) on one mirror leg around the newest flush; expect no
  silent loss in N trials. Then the same on both legs, to record the correlated limit.
- **Budget:** about one machine-day; no code in SNC beyond a profile check.

## 11. Decisions for cody, in plain words

- **FS-1.** Keep ext4/XFS as the only supported file systems, and keep ZFS, btrfs and dm stacks "not supported" in
  the contract. *Recommended: yes.*
- **FS-2.** Add "ZFS mirror on two independent devices" to D02-3 as a fallback single-copy candidate, considered only
  if K2 fails gate 3. *Recommended: yes.* No run without your separate go.
- **FS-3.** State in the contract that restoring a file-system or VM snapshot of an SNC directory is out of contract,
  and that SNC's own checkpoints stay the snapshot primitive (the 2026-11-05 vision's "borrow the ZFS philosophy").
  *Recommended: yes, after Codex and Duet answer Q6.*
- **FS-4.** Drop btrfs and standalone dm-integrity from further consideration. *Recommended: yes.*

Nothing is built or run from this paper without your yes.
