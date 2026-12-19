# B. WAL, durability and crash recovery: outside leads

Worker B, 2026-12-19. Repo read at `/home/claude/snc-server-os` (read-only).

## How to read this

- **Read level** per source: READ (I fetched the source and read the relevant part myself), PARTIAL (read through
  WebFetch, where a helper model extracts and summarises; quotes are not byte-verified; or only part was read),
  SNIPPET-ONLY (search result only).
- **Application label**: CONFIRMED (the source itself says the technique solves that class of problem),
  HYPOTHESIS (my inference that it transfers to SNC), UNRESOLVED.
- Code sources fetched from `raw.githubusercontent.com` are **unpinned** (branch `master`/`main` as of 2026-12-19)
  unless a tag is in the URL. The GitHub API was not reachable, so I could not record commit SHAs. Anyone acting on
  a lead should re-read it at a pinned commit.
- No code was copied. Nothing here is a recommendation to adopt; each lead is an input for the team.
- No page tried to direct me. Nothing to report on that.

## What SNC already has (not repeated below)

Read first: `docs/WAL_FORMAT_V1.md`, `docs/AFR_001_DURABILITY_CONTRACT.md` (fault model FM-1..12, watermark limits
1.1, prior art section 8), `docs/AFR_R49_FIX_DESIGN.md`, `docs/AFR_R33_DISPOSITION.md` (skimmed), `docs/X2_PREREG.md`
section 3, all four `docs/prior_art/` files, `docs/research/TRACKB_PREREQUISITES.md` (dm-log-writes part),
STATUS "Known deviations" and "How durability is tested", register rows R-01/02/03/24/33/46..49 and AFR-D-02.

Already covered in the repo, so only mentioned here where a lead adds to it: CTRL / Protocol-Aware Recovery
(FAST 2018), CORDS (FAST 2017), Bairavasundaram (FAST 2008), etcd WAL chain and consistent index, RocksDB WAL
tracking and recycling, PostgreSQL end-of-WAL and fsyncgate, LMDB, Kafka, Raft, CockroachDB and TiKV raft-engine,
SQLite WAL salts, Oracle lost-write protection, dm-flakey and dm-log-writes, the YDB "I/O after death" article, the
kernel exit-cancel commit, Axboe's 2023 LKML statement, the `errseq` behaviour, and the ext4/XFS buffered fallback
inside `O_DIRECT`.

---

## Lead 1. Pebble "WAL sync" chunk format: the durable offset travels inside the log

**SNC problem.** AFR-D-02 (end-of-log rule), AFR-R-01 (mid-segment damage read as a torn tail), the Rust-only
`MAX_FLUSH` proposal in `WAL_FORMAT_V1.md` ("a valid record further on is corruption").

**What the source says (READ).** Pebble (CockroachDB's storage engine) has three chunk header formats. The newest,
"WAL sync", adds an 8-byte `Sync Offset` to every chunk header. The package comment states the purpose:
"SyncOffset is a promise that the log should have been synced up until the offset", and that this allows
"reading ahead" to decide "whether an invalid or zeroed chunk was an artifact of corruption or the logical end of
the log". It also says why a plain look-ahead for valid later chunks is not enough: "cloud providers may write
blocks out of order".

Mechanism, from the code:
- Writer (`log_writer.go`): after every successful sync it stores the written offset in `syncedOffset`; every chunk
  emitted afterwards carries that value. So chunk N carries the offset that was durable **before** chunk N was
  written. No extra write and no extra sync.
- Reader (`record.go`, `readAheadForCorruption`): on an invalid or zeroed chunk it records the offset of the first
  bad byte, then keeps reading blocks. For each later chunk that has a valid CRC and the right log number, it
  compares that chunk's sync offset with the bad offset. If a later chunk promises durability beyond the bad
  offset, the reader returns the corruption error. If it reaches the end of file without such a chunk, it returns
  an "unexpected EOF" error, which the caller treats as a torn tail.
- Zero handling: a zeroed header is tolerated only in the last few bytes of a 32 KiB block where no header fits;
  elsewhere it is an error that triggers the same read-ahead.

**What it does not do (my reading of the code, INF).** Damage inside the last synced flush, with no later valid
chunk after it, still reads as a clean end. This is the same hole AFR-D-02 already names for option (b): a wholly
lost or zeroed newest flush. Pebble does not close it locally. The package comment itself says detection works
"in some circumstances".

**URLs.**
- https://raw.githubusercontent.com/cockroachdb/pebble/master/record/record.go
- https://raw.githubusercontent.com/cockroachdb/pebble/master/record/log_writer.go
- Licence: BSD-style (3-clause text), https://raw.githubusercontent.com/cockroachdb/pebble/master/LICENSE

**How it could apply to SNC.** This is a fourth shape for AFR-D-02, between (a) and (b): the acknowledged
watermark is piggy-backed on the next flush instead of written to a separate place. For SNC that would mean each
flush frame (or each 4096-byte block) carries "everything up to LSN X / offset Y was synced and may have been
acknowledged". Recovery then has a rule that needs no `MAX_FLUSH` bound: a valid later frame of this segment whose
promise covers the bad position proves damage, so refuse; no such frame means torn tail. Cost is 8 bytes per frame
and zero extra I/O, which matters for the 10% limits in the owner's direction of 2026-11-17. It leaves exactly one
unprotected flush (the newest), so option (a)'s separate watermark, or a replica, is still needed for G-14(b) in a
no-replica configuration. It could narrow what the separate watermark must cover.

**Label.** CONFIRMED that the technique distinguishes mid-log corruption from a torn tail when a later synced
chunk exists (the source states this). HYPOTHESIS that it fits SNC's frame layout and cost limits. Note SNC has one
flush in flight per stream (C2), which is a stronger premise than Pebble's, so SNC may get more from the same field.

**Read level.** READ (both files, the format comment and the two functions).

---

## Lead 2. TigerBeetle journal: evidence ring apart from the data ring, and a bounded torn-write rule

**SNC problem.** AFR-D-02, AFR-R-01, G-14(a)/(b); also the watermark slot layout in the durability contract (the
"four-slot record") and the no-replica case.

**What the source says (READ).** `journal.zig` keeps two on-disk rings: full prepares, and a ring of redundant
prepare headers. The redundant header for an op is written **after** its prepare. On recovery every slot is
classified by a 16-case decision table (labels @A to @P) over: header valid, prepare valid, reserved or not, op
relative to the checkpoint's maximum, and whether checksum, op and view match. Decisions are: nothing to do, fix
the header from the local intact prepare, cut (truncate), or repair from another replica.

Points that add to what SNC has:
1. **A torn write is accepted as torn only when it can be proved.** `torn_prepares` truncates a corrupt prepare only
   if the highest op is certain, which requires that there be no other kind of fault in the range where a newer op
   could hide. The code comment: if another fault exists outside that range, "op_max is not certain, as the faulty
   slot could be the true op_max", so it cannot say whether the prepare was "truly torn (safe to truncate) or
   corrupted (not safe to truncate)".
2. **The number of torn slots is bounded by the number of writes that can be in flight.** More than
   `journal_iops_write_max` torn-looking slots means corruption: "we err on the side of caution and don't truncate
   any prepares".
3. **Evidence records must not all be writable in one torn write.** A compile-time assertion and comment: the
   replica must not write all redundant headers at once, "Otherwise, a crash could lead to a series of torn writes
   making the entire journal faulty."
4. **Single-replica mode refuses.** Comment B: with one replica, "repairing broken/lost prepares over VSR is not an
   option, so if a message is faulty the replica will abort."
5. **Recovery never both loads a header and marks its slot faulty** (comment A walks through a crash sequence where
   doing both lets a later batched header write erase the fault mark).
6. Reserved slots carry their own slot index as `op`, to detect misdirected reads and writes.
7. Case @G names its own residual: "There is a risk of data loss in the case of 2 lost writes."

The safety doc states the model in prose: an explicit storage fault model, data "immutable, checksummed, and
hash-chained", and if a record is corrupt on every replica "the system would safely halt". (Doc statement, not
verified by me in code.)

**URLs.**
- https://raw.githubusercontent.com/tigerbeetle/tigerbeetle/main/src/vsr/journal.zig
- https://raw.githubusercontent.com/tigerbeetle/tigerbeetle/main/docs/concepts/safety.md
- Licence: Apache-2.0, https://raw.githubusercontent.com/tigerbeetle/tigerbeetle/main/LICENSE

**How it could apply to SNC.**
- Point 2 is the same idea as the Rust core's `MAX_FLUSH` rule, stated as a count instead of a byte range: SNC has
  one flush in flight, so more than one damaged region, or damage that is not the last thing in the log, is not a
  crash artefact. That supports making the C++ reader refuse in those cases (AFR-R-01 minimal slice).
- Point 1 gives a precise precondition for discarding a tail: only when the true end of the log is otherwise
  certain. That is a candidate wording for the D-02 rule ("an unacknowledged torn tail MAY be discarded only when
  the node can prove it lies beyond that boundary", G-14(b)).
- Point 3 is a design check for any watermark layout: the watermark slots and the data they vouch for must not be
  coverable by one torn write.
- Points 4 and 7 match SNC's own conclusions (refuse without a second copy; two lost writes are out of budget).

**Label.** CONFIRMED that these rules are how TigerBeetle separates torn writes from corruption (the source says
so). HYPOTHESIS for each transfer to SNC; TigerBeetle's WAL is a fixed-slot ring with a replicated repair path,
SNC's is append-only segments with P5 (the witness compares no LSNs), so the "repair from a replica" decisions do
not transfer without a protocol change (the contract already says this about CTRL, V6).

**Read level.** READ for `journal.zig` (decision table, case notes, `torn_prepares`); READ for `safety.md`.

---

## Lead 3. Other io_uring databases hit AFR-R-49: liburing issue 1627 and TigerBeetle PR 2578

**SNC problem.** AFR-R-49 and `docs/AFR_R49_FIX_DESIGN.md` (flock barrier; option B rejected because a `LOCK_NB`
directory lock cannot tell a live process from a dead one whose I/O is still draining).

**What the sources say (PARTIAL: read through WebFetch from stored copies dated 2026-09-27; not byte-verified).**
- liburing issue 1627, "When using io_uring, file locks can outlive the process", opened by a TigerBeetle
  developer. TigerBeetle flocks its data file at start; after the old process has exited, the new one often fails
  to take the lock. A maintainer (krisman) explains that flock is per open file and is released on the last
  `fput`, which in-flight io_uring operations can delay past `exit()`. Jens Axboe pointed to a patch branch
  (`io_uring-exit-cancel.4`). The reporter declined a graceful-shutdown unlock: the system is crash-only, and
  releasing the lock with I/O outstanding could be unsafe.
- TigerBeetle PR 2578, "io: add retry for flock": the description says the descriptor "actually outlives the
  process itself" because io_uring uses it, so a restarted replica fails with an "another process holds the data
  file lock" error. The fix is a short retry loop; the author saw the lock released "within ~3ms relatively
  consistently" and chose a 50 ms backoff. The author also considered pairing a per-process `fcntl` lock with the
  flock, to back off only when the flock is held **without** a matching `fcntl` lock, and judged it too complex.

**URLs.**
- https://github.com/axboe/liburing/issues/1627
- https://github.com/tigerbeetle/tigerbeetle/pull/2578 (TigerBeetle is Apache-2.0)

**How it could apply to SNC.**
- Independent confirmation of the mechanism in E3 of the R-49 design (flock survives until the last request's file
  reference is dropped) from a second production io_uring database and from a kernel maintainer.
- The reporter's reason for not unlocking at shutdown is the same as SNC's rule "the writer never calls LOCK_UN".
- The `fcntl` + `flock` pair is a way to **tell the two cases apart**: POSIX locks are dropped at process exit
  (SNC's E3 already read `locks_remove_posix` in the exit path), flock only at the last reference. "flock held, no
  POSIX lock" means a dead writer still draining; "both held" means a live process. That could give the 120 s
  barrier a precise refusal message, and it answers the objection that made option B's `LOCK_NB` directory lock
  unusable. It does not change the barrier's safety argument.
- TigerBeetle's ~3 ms versus SNC's measured 15 to 25 ms under dd load are different machines and loads; not
  comparable.
- INF: the branch name `io_uring-exit-cancel.4` and the title of the commit SNC cites as E2 ("io_uring/cancel:
  cancel and wait for all requests on process exit") suggest they are the same work. I did not verify that.

**Label.** CONFIRMED that the problem class exists elsewhere and that a lock wait is what TigerBeetle does.
HYPOTHESIS for the `fcntl` + `flock` diagnostic in SNC (TigerBeetle did not build it).
UNRESOLVED: the R-49 residual "a rollback after the io_fence is not detected". I found no prior art for it.

**Read level.** PARTIAL for both pages. The issue's open/closed state, date and kernel versions were not in the
copy I got. TigerBeetle's current lock code was not read (`src/io/linux.zig` returned 404 on `main`).

---

## Lead 4. QEMU `blklogwrites`: a dm-log-writes-format log with no host kernel module

**SNC problem.** Open problem 3: power loss with volatile caches is not verified, and the dm-log-writes harness
needs root and kernel modules on the host (STATUS: U-2 ran on a GitHub-hosted VM with a loop device).

**What the sources say.**
- Patch cover letter (PARTIAL, WebFetch): the driver takes a raw device and a log device, and "The logging format
  used is the same as in the dm-log-writes target of the Linux kernel device mapper." Stated use: crash and
  filesystem consistency testing, including guests without dm-log-writes. Stated caveat: the log may contain
  writes not yet flushed, which are "outside the bounds of the log until the next flush updates the metadata in
  the log superblock".
- Current source (READ, header and flag handling only): the file says its disk format is "taken from Linux
  drivers/md/dm-log-writes.c" and defines the FLUSH, FUA, DISCARD and MARK flags. A flush from the guest is logged
  with the FLUSH flag; discards with the DISCARD flag. There is an option `log-super-update-interval`.
  **I found no place where the FUA flag or the MARK flag is set on an entry** (grep of the file: both appear only
  in the definitions and the mask).

**URLs.**
- https://lore.kernel.org/all/1530305259-19184-1-git-send-email-ari@tuxera.com/T/
- https://raw.githubusercontent.com/qemu/qemu/master/block/blklogwrites.c (licence: GPL-2.0-or-later, per the
  file header)

**How it could apply to SNC.** Run the SNC node inside a QEMU guest whose data disk goes through `blklogwrites`.
The QEMU process is an ordinary user process on the host, so the host needs no root and no module (root exists
only inside the guest). The log could then be replayed to each flush point with the same replay tooling the
dm-log-writes job uses.

What it can show: the same thing dm-log-writes shows, that every acknowledged write is on the device at the flush
point before its acknowledgement. What it cannot show:
- nothing about a real device that lies about FLUSH/FUA (FM-9);
- no marks from the test (no MARK entries seen in the source), so the harness would have to correlate
  acknowledgements with log positions another way;
- no FUA entries seen in the source. UNVERIFIED RECALL: QEMU's block layer turns a FUA write into a write followed
  by a flush for drivers that do not declare FUA support, which would make guest FUA writes appear as write plus
  flush entries. I did not confirm this at a source. `TRACKB_PREREQUISITES.md` already records that replay "to FUA
  points" has subtleties; this would need the same care;
- replay is sequential, with no reordering or dropping inside a flush epoch (same limit as dm-log-writes).

**Label.** CONFIRMED that the driver writes the dm-log-writes format for crash-consistency testing (cover letter
and source header). HYPOTHESIS that SNC's existing replay harness works on its output unchanged, and that the
io_uring `O_DIRECT` + `RWF_DSYNC` path inside a guest produces a usable flush sequence.

**Read level.** PARTIAL (cover letter via WebFetch); READ (source header, flag definitions, flush and discard
paths; the write path only by grep). Whether the series was merged was not shown in the thread, but the file
exists on QEMU's `master` mirror.

---

## Lead 5. Linux v6.18 direct-I/O source: when `RWF_DSYNC` becomes a FUA write, and atomic (untorn) writes

**SNC problem.** AFR-D-02 cost question; `X2_PREREG.md` line 66 ("INF, which the experiment must check": writing
into a `fallocate`d extent needs a conversion and may cost a journal commit per flush); contract row "Device: FLUSH
and FUA honoured"; torn flushes (AFR-R-01, AFR-R-33).

**What the source says (READ, tag v6.18).**
- `fs/iomap/direct-io.c`: a dsync direct write starts "optimistically" in write-through mode
  (`IOMAP_DIO_WRITE_THROUGH`), but only for datasync-only writes (not `IOCB_SYNC`). A bio gets `REQ_FUA` only if
  the extent is already `IOMAP_MAPPED` (not unwritten, not new), the mapping is not flagged shared or dirty, and
  the device has no volatile cache or supports FUA (`iomap_dio_can_use_fua`). If any bio goes out without FUA the
  write-through flag is cleared, and completion calls `generic_write_sync` (the fsync path, which includes the
  cache flush). The comment on the helper says FUA is used for "a pure data I/O that doesn't require any metadata
  updates (including after I/O completion such as unwritten extent conversion)".
- The sync result is folded into the write's completion value (`ret = generic_write_sync(iocb, ret)`), so a
  failed sync surfaces on the same write completion.
- `Documentation/block/writeback_cache_control.rst`: `REQ_FUA` means completion "is only signaled after the data
  has been committed to non-volatile storage"; for devices without FUA support the block layer emulates it with a
  flush after the write.
- `Documentation/filesystems/ext4/atomic_writes.rst`: "Atomic (untorn) block writes ensure that either the entire
  write is committed to disk or none of it is." ext4 supports them only with direct I/O, only if the device
  supports hardware atomic writes; single filesystem block since v6.13, multi-block only with bigalloc. Issued via
  `pwritev2()` with `RWF_ATOMIC`. The doc warns that a write over a mix of mapped and unwritten extents must be
  avoided, because unwritten-to-written conversion happens at I/O completion and a failure mid-write could leave
  new data over mapped areas and stale data over unwritten ones.

**URLs.**
- https://raw.githubusercontent.com/torvalds/linux/v6.18/fs/iomap/direct-io.c (GPL-2.0)
- https://raw.githubusercontent.com/torvalds/linux/v6.18/Documentation/block/writeback_cache_control.rst
- https://raw.githubusercontent.com/torvalds/linux/v6.18/Documentation/filesystems/ext4/atomic_writes.rst

**How it could apply to SNC.**
- SNC `fallocate`s segments and spares without writing them (`storage.cpp:848`, `:1087`; STATUS "allocated ahead,
  not zeroed ahead"). Per the iomap source, a WAL flush into an unwritten extent cannot be a single FUA write; it
  ends in the fsync path. That turns the X2 prereg's INF into a source-level fact for the generic iomap layer.
  It also means the cost comparison between a separate watermark write and today's baseline depends on whether
  segments are pre-written, as X2 arm B1 already plans to measure.
- Atomic writes are a possible way to make a small flush untearable (a group that fits one atomic unit could not
  be torn, which is the trigger of AFR-R-33). It depends on device support, which is unknown for the R640's data
  SSD, and on never writing across mapped/unwritten boundaries, which again points at pre-written segments.

**Label.** CONFIRMED for the kernel behaviour (source and kernel docs). HYPOTHESIS for both applications.
Limits of what I read: the generic iomap code only. I did not read ext4's or XFS's `iomap_begin` to see which
flags they set for SNC's exact case, and I did not check io_uring's path into it.

**Read level.** READ.

---

## Lead 6. ScyllaDB commitlog: per-sector trailer that separates "stale", "zero" and "corrupt"

**SNC problem.** AFR-R-01, AFR-R-24 (naming the damage), the reading rule in `WAL_FORMAT_V1.md` ("An invalid
position inside a block whose rest is zero is padding ... A zero block, or anything else, ends the segment").

**What the source says (READ).** The writer reserves a few bytes at the end of every aligned sector and fills them
with the segment id and a CRC over the sector plus that id ("include segment id in crc:ed data"). The reader, per
sector:
- all zero: accepted as pre-allocated space;
- CRC mismatch on a non-zero sector: throws a data-corruption error;
- CRC valid but the id is another segment's: throws a truncation error (stale content of a recycled file, so the
  log ended before here).
Chunk headers carry their own CRC over the segment id and position; if one is bad, the reader stops trusting the
"next" pointer, counts the rest of the file as corrupt, and raises a corruption error after replaying what came
before. A closed segment that ends before the file's end gets a terminating zero block.

**URL.** https://raw.githubusercontent.com/scylladb/scylladb/master/db/commitlog/commitlog.cc
**Licence.** ScyllaDB Source Available licence (file
https://raw.githubusercontent.com/scylladb/scylladb/master/LICENSE-ScyllaDB-Source-Available.md, version 1.1). It is
not an open-source licence and its text opens with an acceptance clause on use; I read the source file only to
describe the idea and accepted nothing. Treat this lead as ideas only.

**How it could apply to SNC.** A three-way classification at block granularity (zero / stale-but-self-consistent /
damaged) is finer than SNC's current "anything else ends the segment". With the per-segment nonce that X2 arm F
already proposes for each frame, a block that fails its CRC and is not zero is positively "damaged", not "end".
INF: Scylla does not distinguish a torn final sector from a corrupt one; both raise the corruption error, i.e. it
errs toward reporting. That is the opposite default from SNC's C++ reader today.

**Label.** CONFIRMED that the trailer lets the reader tell recycled content from corruption (the code throws
different errors). HYPOTHESIS for SNC. It does not address a lost newest flush.

**Read level.** READ (writer's sector checksum loop; reader's `read_data` and `read_chunk`).

---

## Lead 7. Jepsen NATS 2.12.1: one or two damaged nodes of five lost half the acknowledged writes

**SNC problem.** G-14(a) (refuse on damage), and the contract's own open point in 1.1 and 8.1: under P5 nothing
stops a damaged node from being the one promoted.

**What the source says (PARTIAL, WebFetch).** Jepsen injected single-bit errors and truncations into NATS
JetStream's on-disk block files on a minority of nodes. In one run this "caused NATS to lose 679,153 acknowledged
writes out of 1,367,069 total". Damaged snapshot files on two nodes led those nodes to delete all files in the
stream directory, and one of them became metadata leader. Separately, with the default of flushing only every two
minutes, simulated power loss (LazyFS) lost acknowledged writes, and a single OS crash combined with pauses or
partitions produced loss and a lasting split brain. Issues cited: 7549, 7556, 7564, 7567. The report notes NATS has
checksums and that "more thorough testing of these mechanisms seems warranted".

**URL.** https://jepsen.io/analyses/nats-2.12.1

**How it could apply to SNC.** It is a current, public example of the exact failure SNC's contract warns about:
local detection existed, but a damaged member took part in leadership and the healthy majority's data was
discarded. It supports a test the register already calls for (storage-damage injection, "acknowledged-set subset
of recovered-set, or named refusal") being run **with promotion in the loop**: damage one member's newest segment,
then force a failover onto it.

**Label.** CONFIRMED as a real incident class (the report). HYPOTHESIS that the same test shape finds anything in
SNC.

**Read level.** PARTIAL.

---

## Lead 8. SSD behaviour under real power cuts (Zheng et al., FAST 2013)

**SNC problem.** FM-9 and the contract's device row ("power-loss protection **not verified** (E-3)"; "512-byte
sector writes atomic"). Open problem 3.

**What the source says (PARTIAL, WebFetch of the PDF).** 15 SSDs from five vendors, power cut by a hardware
circuit, more than 3,000 cycles. 13 of 15 misbehaved. Counts by type: bit corruption 3, shorn writes 3,
unserializable writes 8, metadata corruption 1, dead device 1. Of four drives with power-loss protection, two
failed. Workloads used `O_SYNC` and `O_DIRECT`; serialization errors still occurred, which the authors attribute to
drives holding recent writes in volatile buffers despite flush requests. Shorn writes happened inside 4 KB
records, always in multiples of 512 bytes.

**URLs.**
- https://www.usenix.org/system/files/conference/fast13/fast13-final80.pdf
- https://usenix.org/conference/fast13/technical-sessions/presentation/zheng

**How it could apply to SNC.**
- It is direct evidence that no replay-based harness (dm-log-writes, blklogwrites, LazyFS) can verify problem 3:
  those tools assume the device honours flush. Only a physical power-cut test on the R640's data SSD can.
- The 512-byte granularity of shorn writes is consistent with the contract's "512-byte sector writes atomic"
  premise, and inconsistent with any assumption that a 4096-byte block is atomic. SNC's flush pads to 4096.
- "Unserializable writes" (a later write survives while an earlier acknowledged one is lost) is the fault class
  Pebble's comment in Lead 1 worries about, and the one a chained or offset-carrying frame can detect.
- Caveat: 2013 consumer and enterprise devices; says nothing about the R640's drive.

**Label.** CONFIRMED for the observations. HYPOTHESIS for relevance to current NVMe/SAS devices.

**Read level.** PARTIAL.

---

## Lead 9. LazyFS and CuttleFS (FUSE fault injectors): what they can and cannot show for SNC

**SNC problem.** Open problem 3 (lower-privilege tooling) and problem 4 (fsync/EIO handling, FM-12).

**What the sources say.**
- LazyFS README (READ) and paper (PARTIAL, WebFetch; Ramos et al., PVLDB 17(11), 2024): a FUSE passthrough
  filesystem with its own page cache that reaches the backing filesystem only on an explicit sync. Faults:
  `clear-cache` (drop everything unsynced), `torn-op` (split one write into parts and persist a chosen subset, then
  crash), `torn-seq` (persist a chosen subset of consecutive writes), and crash-before/after a named operation.
  Controlled through a FIFO. Needs FUSE 3 and `user_allow_other` in `/etc/fuse.conf`; no kernel module of its own.
  Stated limits in the paper: "Solutions that bypass the OS cache (e.g., use the O_DIRECT flag) are out of
  scope", and it "does not allow assessing the durability of metadata". Jepsen's integration defaults its user to
  root.
- Fsync-failure paper (PARTIAL, WebFetch; Rebello et al., ATC 2020) and CuttleFS README (READ): CuttleFS is a FUSE
  filesystem (Python, libfuse 3.8, fusepy) with a private page cache that emulates how ext4-ordered, ext4-data, XFS
  and Btrfs behave after a failed fsync. Paper findings relevant here: all three filesystems mark pages clean after
  a failed fsync; ext4 in data-journal mode reports the failure on the **next** fsync; recommendation 8,
  "Applications should read the on-disk content of files when performing recovery"; and direct I/O avoids the
  false-failure class because the page cache is bypassed.

**URLs.**
- https://raw.githubusercontent.com/dsrhaslab/lazyfs/main/README.md (MIT per
  https://raw.githubusercontent.com/dsrhaslab/lazyfs/main/LICENSE; note the README badge links to a BSD-3 page but
  is labelled MIT, and the LICENSE file says MIT)
- https://www.vldb.org/pvldb/vol17/p3017-ramos.pdf
- https://jepsen-io.github.io/jepsen/jepsen.lazyfs.html
- https://files.usenix.org/s3fs-public/cdn/atc20-rebello.pdf
- https://raw.githubusercontent.com/WiscADSL/cuttlefs/master/README.md (MIT per
  https://raw.githubusercontent.com/WiscADSL/cuttlefs/master/LICENSE)

**How it could apply to SNC.**
- Not a replacement for dm-log-writes on the WAL. SNC's WAL is `O_DIRECT`, which LazyFS declares out of scope.
  Worse, SNC falls back to buffered I/O when a filesystem refuses `O_DIRECT` (`storage.cpp:837-839`), and the
  contract puts the buffered WAL "outside every guarantee". HYPOTHESIS: on a FUSE mount SNC might silently take
  that fallback, so a LazyFS run could end up testing a configuration SNC does not support. Whether LazyFS's FUSE
  mount accepts or refuses `O_DIRECT` opens is UNRESOLVED (not in the README or the paper extract).
- Possible narrow use: SNC's small record files are written buffered with `write` + `fsync`
  (`storage.cpp:264`, `:371`, `:400`). `torn-op` and `clear-cache` could exercise recovery of those files with no
  kernel module. But metadata durability (the renames and directory syncs those files depend on) is exactly what
  LazyFS says it does not assess.
- CuttleFS is the only tool found that emulates per-filesystem **post-failure** fsync behaviour without a
  device-mapper error target. It could drive the FM-12 paths for the buffered record files. The Rust README
  already notes the ext4 `data=journal` case; the paper adds little beyond what the contract's `errseq` analysis
  already has.

**Label.** CONFIRMED for what the tools do and their stated limits. HYPOTHESIS for the narrow uses. For SNC's
`O_DIRECT` WAL: these tools do not apply as designed.

**Read level.** READ (both READMEs, both licences); PARTIAL (both papers, the Jepsen page).

---

## Lead 10. ALICE and CrashMonkey: checked, limited gain

**SNC problem.** Open problem 3; crash-state coverage beyond "replay to each flush".

**What the sources say (PARTIAL, WebFetch).**
- CrashMonkey (Mohan et al., OSDI 2018): "implemented as two kernel modules and a set of user-space utilities"; a
  crash "is simulated only after each persistence point"; "it does not re-order IO requests to create different
  crash states"; it targets filesystems, treating them as a black box.
- ALICE (Pillai et al., OSDI 2014): builds crash states from an application's system-call trace under an "abstract
  persistence model" of what a filesystem may reorder or split; for appends it adds states where blocks "are filled
  with random data", and found that zeros instead of garbage "still causes failure". 60 vulnerabilities in 11
  applications. `O_DIRECT`, AIO and io_uring are not mentioned. How traces are captured is not stated in the text
  I got.

**URLs.**
- https://www.usenix.org/system/files/osdi18-mohan.pdf
- https://cs.uwaterloo.ca/~alkiswan/papers/alice-osdi14.pdf

**How it could apply to SNC.** CrashMonkey needs kernel modules and explores fewer states than the dm-log-writes
job already does for SNC's purpose, so it adds nothing. ALICE works at the system-call level with no kernel
module, and its model covers the things SNC's directory handling depends on (rename without a directory sync on
the shard, spare adoption, `io_fence` and record files written by tmp, fsync, rename, directory fsync). INF: WAL
writes submitted through an io_uring ring are not individual write system calls, so a syscall trace would miss
them; ALICE could only see SNC's synchronous `pwritev2` fallback and the metadata files.

**Label.** CONFIRMED for the tools' stated scope. HYPOTHESIS that ALICE's model can be pointed at SNC's metadata
file sequences. ALICE's code and licence were not checked.

**Read level.** PARTIAL.

---

## Checked and found to add nothing

- **PostgreSQL 18 io_uring AIO** (https://wiki.postgresql.org/wiki/AIO, PARTIAL): the wiki describes asynchronous
  reads as merged and writes as work in progress, and says nothing about in-flight I/O when a backend dies. No
  lead for AFR-R-49. The page does not name version 18; I did not read the release documentation.

## Summary against the five open problems

| Open problem | Leads | State |
|---|---|---|
| 1. Mid-segment damage read as torn tail; AFR-D-02 | 1 (Pebble sync offset), 2 (TigerBeetle rules), 6 (Scylla sector trailer) | A fourth D-02 shape exists in production (watermark piggy-backed in the log). None of the three detects a lost newest flush locally; that still needs a separate watermark or a replica |
| 2. AFR-R-49 and its residual | 3 | Mechanism independently confirmed; a diagnostic idea (`fcntl` + `flock`). Residual (rollback after `io_fence`): nothing found, UNRESOLVED |
| 3. Power loss with volatile caches; harness privilege | 4 (QEMU blklogwrites), 8 (SSD study), 9, 10 | A no-host-root route to the same evidence as dm-log-writes probably exists (HYPOTHESIS). No software tool can verify a device's flush honesty |
| 4. fsync/EIO | 5 (sync error returns on the write completion), 9 (CuttleFS) | Little new beyond the contract's own analysis |
| 5. Group commit and torn groups (R-33) | 5 (atomic writes), 2 | Atomic writes could make a small group untearable on supporting hardware (HYPOTHESIS, device support unknown) |

## Could not reach / only partly read

- **GitHub API** (`api.github.com`): refused for these repositories, so no commit SHAs; all raw GitHub code reads
  are unpinned branch heads except the Linux files (tag v6.18).
- **TigerBeetle `src/io/linux.zig`**: 404 on `main` (the file has moved or been renamed); the current flock retry
  code was not read. `src/io.zig` also 404.
- **liburing issue 1627 and TigerBeetle PR 2578**: read only through WebFetch from stored copies of 2026-09-27;
  open/closed state, dates, merge status and later comments unknown.
- **FoundationDB `DiskQueue.actor.cpp`**: 404 at the path I tried on `main`; FoundationDB's end-of-log handling
  was not read at all.
- **par.nsf.gov** (alternate copy of the fsync paper): blocked by the session's network settings. The paper was
  read via files.usenix.org instead, through WebFetch.
- **qemu.googlesource.com**: blocked by the session's network settings. The QEMU file was read from the GitHub
  mirror instead. QEMU's QAPI documentation for the driver's options was not read.
- **Iowa State copy of the SSD paper**: returned a "Request Rejected" page. Read from usenix.org instead.
- **All papers** (LazyFS, fsync failures, CrashMonkey, ALICE, SSD power fault) and the **Jepsen NATS report**:
  read through WebFetch only, so every quote from them is PARTIAL and not byte-verified. ALICE's Table 1 and
  Table 3 came through garbled and are not used.
- **Not searched or not read in this pass** (named in the brief): SQLite's own end-of-WAL rule beyond what
  `X2_PREREG.md` has; Seastar, Glommio and QuestDB handling of in-flight io_uring requests at kill; Kafka and
  bbolt beyond the repo's prior-art files; CuttleFS's device-mapper module; LKML threads beyond those the R-49
  design already cites; nbd-based harnesses; libeatmydata-style interposers.
- **Pebble**: I read the reader and writer of the sync-offset format, not the code that decides when the format is
  enabled, nor any design document or issue for it. A search for one returned nothing relevant.
- **ext4/XFS `iomap_begin`**: not read, so Lead 5's statement about SNC's exact write path is at the generic iomap
  layer only.
