# A stale checkpoint image under the current part header: does recovery notice? (AFR-R-53)

Status: **evidence and a proposed fix design, docs and an experiment only.** No engine, wire or format change. The
fix in section 6 is a design note for review; nothing here is authorized to build. Base: `main` at `e6847c65`.
Labels: FACT-RUN (run here), FACT-CODE (read in code), EXT (outside source, cited), INF (inference).

Question (Codex, Q4 on PR #628, comment 8016242920): can an older, valid checkpoint IMAGE left in place under the
current part header (a lost or misdirected write of the newer image) pass recovery, and if so does recovery serve
older state or lose acknowledged writes? Checked in both engines.

## 1. Result

**C++: yes, silently.** A checkpoint part whose body is older but valid, under the current header, recovers with no
error and no log line. Acknowledged writes made before the newer checkpoint began are lost; a deleted object comes
back and an acknowledged create disappears. Recovery refuses only when the stale body changes the object count, breaks
a record CRC, carries the old header, or puts an object in the wrong shard's part.

**Rust: not applicable.** The Rust core writes no checkpoints and refuses any superblock that names one
(`rust/src/shard.rs:111-113`), FACT-RUN below. Its recovery replays the whole WAL.

Every C++ case: one shard (two in cases 9 and 10), checkpoint A, acknowledged changes, checkpoint B (which deletes A),
clean stop, the disk state built by hand, recovery in a forked child, every object compared with the acknowledged
history. Three runs, identical output (`experiments/ckpt_stale_image/output_cxx.txt`). FACT-RUN.

| Case | Disk state built | C++ outcome |
|---|---|---|
| 1 | B's part = B's header block + A's whole body (X deposited +5 between A and B) | **silent wrong state**: X = 1000, acknowledged 1005 |
| 2 | only X's IMAGE record in B's part replaced by A's (one record stale, same length) | **silent wrong state**: X = 1000, acknowledged 1005 |
| 3 | A's whole part, its own header (seq A), in place of B's part | refuses: `bad checkpoint part header` |
| 4 | as 1, but X changed again after B began (+7, in the WAL above B's start LSN) | recovers correctly: X = 1012 (the WAL record's newer version wins) |
| 5 | Z emptied and deleted, W created between A and B (same count); B's header + A's body | **silent wrong state**: Z back with 1000 (deleted), W absent (acknowledged create lost) |
| 6 | Z deleted between A and B, no create (A has one object more); B's header + A's body | refuses: `checkpoint part object count mismatch` |
| 7 | B's body zeroed (a lost write to a new file reading as zeros) | refuses: `corrupt checkpoint part` |
| 8 | B's part cut after its first record | refuses: `checkpoint part object count mismatch` |
| 9 | two shards; each of B's parts gets A's body of its own stream | **silent wrong state**: X = 1000 (acked 1005), Y = 1000 (acked 1009) |
| 10 | two shards; B's part bodies swapped between streams, each under its own header | refuses: `record in the wrong shard's stream` |
| 11 | A's parts and manifest restored beside B's, A's manifest also under B's name | starts from checkpoint **2 (A)** while the superblock names 3 (B); correct here only because A's WAL was still on disk (section 2, item 5) |

Rust (`experiments/ckpt_stale_image/output_rust.txt`, FACT-RUN): a directory with one account and a deposit, its
superblock rewritten one generation later naming checkpoint 2, is refused at open with
`Unsupported("checkpoint 2 (checkpoints are a later slice)")`.

## 2. What binds a part to its checkpoint today (C++)

1. **Part header** (`shard.cpp:2501-2511`, checked in `scan_part`, `storage.cpp:943-952`): magic, format, stream,
   checkpoint `seq`, `space_uuid`, CRC. It is the file's first 4 KiB block; the records start at offset 4096.
   FACT-CODE. It binds only itself: nothing in it covers the bytes after it.
2. **IMAGE records** (`shard.cpp:2825-2826`, `wal_format.cpp:29-59`): each has its own CRC over its header and
   payload, the object's `last_lsn`, ObjectID and version. Nothing names the checkpoint, its seq or a nonce. FACT-CODE.
   A per-record check on `lsn` cannot help: an object unchanged since an older checkpoint legitimately carries an old
   `last_lsn` (INF).
3. **Manifest** (`storage.cpp:680-748`): CRC over the whole file; per part `stream`, `objects` and `bytes`.
   Recovery compares `objects` with the records it read (`engine.cpp:1351-1354`, `:1416-1419`). **`bytes` is written
   and never checked.** No digest of the part's content. FACT-CODE.
4. **Superblock** names the checkpoint (`active_ckpt`, `engine.cpp:1211-1216`), and the manifest is found by that
   seq's directory name. FACT-CODE.
5. **The manifest's own `seq` is not compared with `active_ckpt`** at start (`engine.cpp:1213-1216`; only
   `lease_high_water`, `storage.cpp:1373-1376`, checks it). Recovery then reads parts from `ckpt/<m.seq>/`. Case 11
   shows it starting from checkpoint A under a superblock that names B. FACT-CODE, FACT-RUN.
6. **WAL replay starts at the manifest's `start_lsn`** per stream (`engine.cpp:1330`, `:1363`), and reclaim deletes
   segments wholly below it (`engine.cpp:1832-1873`). A write acknowledged before B began exists, after B, only in B's
   images. Install keeps the higher version (`shard.cpp:1952`), so a newer WAL record above `start_lsn` still wins
   (case 4). FACT-CODE, FACT-RUN.

So what a stale body must preserve to pass: same object count per part, every record individually valid, every
object in its own shard's part, and the current header block. Length is not required for the whole-body case (the
manifest's `bytes` is unchecked); it is for a record spliced in the middle (case 2), where the records after it must
still parse. INF from items 1-3, consistent with cases 1-10.

## 3. Physical reachability (INF; not run)

Ordinary crashes do not produce this state: every checkpoint writes new files in a new directory
(`ckpt_dir(seq)`, `O_CREAT|O_TRUNC`, `shard.cpp:2497-2498`), syncs each part before the manifest, and the manifest
before the superblock (`engine.cpp:1742-1826`). A crash before the superblock switch recovers from A (S3 T7, S4-T5).

What can produce it, each a fault the durability contract keeps in scope (`AFR_001_DURABILITY_CONTRACT.md` 1):

- **FM-3, one lost write**, to a block of B's part, where the device keeps what was on that LBA before. That is an
  older valid image only if the file system gave B's part blocks freed from an older part (A's own blocks are still
  live while B is written; A-1's were freed when A committed) and the layout matches at that offset. Layout matches
  when the object set, order and sizes are unchanged between those checkpoints: fixed-size types (Account is 200
  bytes) and a stable object set make that the common case, not the exception (INF; the map walk order and the
  allocator's block choice were not measured).
- **FM-6, one misdirected write**: B's block lands elsewhere and B's intended LBA keeps its old content; same
  condition.
- **FM-15** (out of scope): a tool or operator copying an older part's body. Listed because case 1 is what it looks
  like.

A single lost 4 KiB block inside a part whose records do not line up with the older layout fails a record CRC and
refuses (case 7's mechanism). The silent outcome needs the whole affected range to hold matching older records.
Whether ext4 or XFS ever hand a new file the blocks an older part freed, at the same offsets, was **not measured**;
a dm-log-writes or dm-flakey run on the hosted durability workflow could (section 7).

Seeding copies the checkpoint's files as they are (`seed.cpp:180-186`), so a stale part on a primary would be copied
to a seeded standby and recovered there too (FACT-CODE for the copy; INF for the effect).

## 4. Classification

The contract requires FM-3 and FM-6 to be detected and refused, never silent (G-14(a), contract 1). Cases 1, 2, 5
and 9 are silent wrong state reachable from one in-scope media fault under the conditions of section 3, so this is a
**DEFECT** against G-14 (proposed). It is not covered by D-02 (WAL end of log) or O-FLOOR (publish, floor and reclaim
ordering): both assume the checkpoint content is what was written. Registered as **AFR-R-53** in
`docs/SNC_GUARANTEES.md` section 13.

Severity proposed: **silent loss of acknowledged writes, medium**. The trigger is one media fault plus a layout
coincidence (section 3), as with AFR-R-48 and AFR-R-50, which are also rated medium. The effect includes resurrected
deletes and lost creates (case 5), not only older balances.

## 5. How other systems bind file contents to the record that names them (EXT, own words)

Fetched 2026-12-24 from each project's default branch.

| System | What the parent record holds about the child | Catches a stale but valid child? |
|---|---|---|
| ZFS | every block pointer carries the child's 256-bit checksum and its birth txg (`include/sys/spa.h`, block pointer layout comment, "checksum[4] 256-bit checksum of the data this bp describes") | yes, for every block reachable from the committed tree: a stale block has another checksum |
| btrfs | a parent's key pointer carries the child's expected generation; a mismatch is "parent transid verify failed" (`fs/btrfs/disk-io.c`, `btrfs_buffer_uptodate`), on top of per-block checksums | yes, for metadata blocks |
| WiredTiger | an address cookie is a (file offset, size, checksum) triple (`src/block/block_addr.c`, "Address cookies are a file offset, size and checksum triplet"); the checkpoint's root cookie lives in the metadata | yes: the reader checks the block against the checksum in the cookie that pointed to it |
| RocksDB | the MANIFEST's per-file metadata has `file_checksum`, `file_checksum_func_name` and an SST `unique_id` (`db/version_edit.h` `FileMetaData`); `verify_sst_unique_id_in_manifest` (default true, `include/rocksdb/options.h`) checks the unique ID on open, "ensures an SST file is not overwritten or misplaced"; the whole-file checksum needs `file_checksum_gen_factory` (default nullptr) and is checked by explicit verification, not on every open | whole-file swaps on open, yes; a stale block inside the right file only with the file checksum and an explicit verify |
| PostgreSQL base backup | the backup manifest lists a checksum per file, and the manifest itself is checksummed (SHA-256) (`src/backend/backup/backup_manifest.c`) | yes, when `pg_verifybackup` runs; not checked by recovery itself |
| LevelDB | the MANIFEST holds file number, size and key range only (`db/version_edit.h` `FileMetaData`) | no: per-block CRCs only, the same position as SNC today |

The common answer: the record that names a file (or block) carries a digest of its content, and the reader checks the
child against the parent's digest, not only against its own CRC. SNC already has the parent record (the CRC'd
manifest, named by the superblock); it lacks the digest.

## 6. Smallest fix (design note, NOT authorized to build)

**F-1 (recommended): a content digest per part in the manifest, checked on load.**

1. While a shard writes its part, it keeps a running CRC32C over the IMAGE records' own CRC fields in write order
   (4 bytes per record; each record's CRC already covers that record's bytes, `wal_format.cpp:45-46`). The shard
   computes these CRCs already, so the added cost is one CRC32C step per record, not a second pass over the data (INF;
   not measured).
2. `CheckpointResult` returns it; `Manifest::Part` gains `digest` beside `objects` and `bytes`.
3. `scan_part` recomputes it while reading and refuses (`storage_fatal`, as today's count mismatch) if the digest,
   the object count or **`bytes`** (file size = 4096 + `bytes`) differs.
4. At start, refuse a manifest whose `seq` is not the superblock's `active_ckpt` (closes case 11's mix-up for free).

What it closes: cases 1, 2, 5 and 9 refuse. A stale record changes the chain unless it is byte-identical to the new
one, which is harmless. A different record with a colliding CRC32C is the same 2^-32 per-record bound the record CRC
already accepts (INF). Seeding needs no change: the standby receives the manifest with the digest and its recovery
checks the parts it received.

What it changes: the manifest layout (one u32 per part), so a format bump. The manifest carries the shared
`kFormatVersion` (`storage.cpp:683`), already 2 on main since D02-1; F-1 would need 3, or a manifest-only version,
with the same no-carry-forward rule D02-1 used for v1 directories (`AFR_D02_END_OF_LOG_DESIGN.md` 5.2). A format
change needs cody's explicit yes (project rule).

Alternatives considered and not recommended:

- **F-2, checkpoint seq or nonce in every IMAGE record.** Catches cross-checkpoint staleness by itself, but changes
  the record format shared with the WAL, costs 8 bytes per object, and still needs the count check for dropped
  records. Larger for the same coverage.
- **F-3, a digest trailer in the part file.** The trailer is written last and can itself be lost or stale; binding it
  needs the manifest anyway. Same as F-1 with one more write.
- **F-4, a whole-body hash** (instead of the chain of record CRCs). Same coverage, one more pass over every byte
  written and read.

Residuals with F-1: a whole older checkpoint restored together with an older superblock (file-level rollback, FM-8
and R-23, open); two media faults (out of budget); the Rust core, which needs the same rule when it gets checkpoints.

## 7. Not run, unresolved

- Physical reachability on a real file system: whether ext4 or XFS place a new part on blocks freed by an older one
  at matching offsets, and a lost-write injection on a part (dm-flakey `drop_writes` or dm-log-writes replay) with a
  known acknowledged history. Possible on the hosted `durability.yml` VM workflow; not authorized here.
- The checkpoint walk order across checkpoints (`map_.for_each`) and how often layouts match with a mixed-size type.
- A partially stale part across a 1 MiB chunk boundary (a lost whole chunk write): by section 2 it refuses unless the
  older chunk's records line up, untested.
- No C++ or Rust code was changed; no R640 run.

## 8. Reproduction

C++ (build `snc_core` first as in the README; the experiment is not part of the build):

    g++ -std=c++20 -O1 -Iinclude -Itests experiments/ckpt_stale_image/repro.cpp build/libsnc_core.a \
        build/libsnc_tls.a /opt/openssl-3.5.10/lib/libssl.a /opt/openssl-3.5.10/lib/libcrypto.a \
        -lmimalloc -lxxhash -luring -lpthread -ldl -o /tmp/ckstale && /tmp/ckstale

Rust: `cp experiments/ckpt_stale_image/rust_check.rs rust/examples/ && (cd rust && cargo run -q --release --example
rust_check)`, then remove the copy.
