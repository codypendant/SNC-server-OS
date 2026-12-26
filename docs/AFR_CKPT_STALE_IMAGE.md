# A stale checkpoint image under the current part header: does recovery notice? (AFR-R-53)

Status: **evidence and a proposed fix design, docs and an experiment only.** No engine, wire or format change. The
fix in section 6 was a design note; it is now built in format 3 (section 9). Base: `main` at `e6847c65`.
Labels: FACT-RUN (run here), FACT-CODE (read in code), EXT (outside source, cited), INF (inference).

Revision 2 (Codex HOLD at `890ac039`, comment 8017308679): sections 3 and 4 separate the demonstrated recovery
defect from conditional reachability (case 9 a two-part stress case, case 2 not a device write boundary, no claim
that matching layouts are common); section 6 digests the body bytes, states the digest as a part-level check,
covers the seq check at both manifest reads and a retried checkpoint reusing its seq. No result changed.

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
| 2 | only X's IMAGE record in B's part replaced by A's (one record stale, same length; a recovery check, not a one-fault shape, section 3) | **silent wrong state**: X = 1000, acknowledged 1005 |
| 3 | A's whole part, its own header (seq A), in place of B's part | refuses: `bad checkpoint part header` |
| 4 | as 1, but X changed again after B began (+7, in the WAL above B's start LSN) | recovers correctly: X = 1012 (the WAL record's newer version wins) |
| 5 | Z emptied and deleted, W created between A and B (same count); B's header + A's body | **silent wrong state**: Z back with 1000 (deleted), W absent (acknowledged create lost) |
| 6 | Z deleted between A and B, no create (A has one object more); B's header + A's body | refuses: `checkpoint part object count mismatch` |
| 7 | B's body zeroed (a lost write to a new file reading as zeros) | refuses: `corrupt checkpoint part` |
| 8 | B's part cut after its first record | refuses: `checkpoint part object count mismatch` |
| 9 | two shards; each of B's parts gets A's body of its own stream (two-part stress case, not one fault) | **silent wrong state**: X = 1000 (acked 1005), Y = 1000 (acked 1009) |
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

- **FM-3, one lost write**, to B's part, where the device keeps what was on those LBAs before. That is an older
  valid image only if the file system gave B's part blocks freed from an older part (A's own blocks are still live
  while B is written; A-1's were freed when A committed, and an unpublished attempt's when a retry truncated it,
  section 6) and the older records line up exactly at those offsets.
- **FM-6, one misdirected write**: B's write lands elsewhere and B's intended LBAs keep their old content; same
  condition.
- **FM-15** (out of scope): a tool or operator copying an older part's body. Listed because case 1 is what it looks
  like.

Which constructed cases map to one fault (corrected after Codex's review at `890ac039`):

- **Cases 1 and 5: one aligned stale body block.** The whole body is one 4 KiB block at offset 4096 (512 and 768
  bytes; Account records are 256 bytes each), under the current header block. That is the clean one-fault shape: one
  block holding matching older records, the header current. In these small parts the header and the body go out in
  the same `pwrite` (the first chunk, `shard.cpp:2509-2511`, up to 1 MiB), so keeping the header while losing the body
  block needs the device to lose part of one request; for a part larger than one chunk, every later 1 MiB chunk is
  its own write request, and losing one whole chunk write is FM-3 as the contract defines it (INF).
- **Case 2: a record spliced inside a block.** It shows that recovery accepts a single stale record. It does not show
  a device write boundary at a record: a lost or misdirected block would replace every record in it, so the one-fault
  form of case 2 is case 1's shape.
- **Case 9: two-part stress case.** It replaces the bodies of two separate shard files. No single device request
  spans both, so it is not a one-fault case; it shows that each part is judged on its own.
- **Case 11** needs an older checkpoint's files to survive under their names, which is a different fault (lost
  unlinks plus a stale manifest) and is listed for the seq check only.

How often an older part's freed blocks are reused for a newer part at the same offsets, and how often layouts match,
was **not measured**: map walk order (`map_.for_each`), object set changes and the allocator's block choice all
decide
it. A single stale block whose records do not line up with the current layout fails a record CRC and refuses (case
7's mechanism). A dm-log-writes or dm-flakey run on the hosted durability workflow could measure reachability
(section 7).

Seeding copies the checkpoint's files as they are (`seed.cpp:180-186`), so a stale part on a primary would be copied
to a seeded standby and recovered there too (FACT-CODE for the copy; INF for the effect).

## 4. Classification

Two separate claims. **Demonstrated (FACT-RUN):** recovery accepts a stale but valid part body under the current
header and serves wrong state with no error (cases 1, 2, 5, 9). **Conditional (INF):** that one in-scope media fault
(FM-3 or FM-6) can produce the case 1 / case 5 shape, if an older part's freed blocks are reused at matching offsets
(section 3); not measured. The contract requires FM-3 and FM-6 to be detected and refused, never silent (G-14(a),
contract 1), and recovery has no check that would refuse this shape, so this is a **DEFECT** against G-14
(proposed). It is not covered by D-02 (WAL end of log) or O-FLOOR (publish, floor and reclaim
ordering): both assume the checkpoint content is what was written. Registered as **AFR-R-53** in
`docs/SNC_GUARANTEES.md` section 13.

Severity proposed: **silent loss of acknowledged writes, medium**. The trigger is one media fault plus block reuse at
matching offsets (section 3, not measured), as with AFR-R-48 and AFR-R-50, which are also rated medium. The effect includes resurrected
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

**F-1 (recommended): a content digest per part in the manifest, checked on load.** Revised after Codex's review at
`890ac039`: a streaming digest over the actual ordered body bytes, not a chain of record CRCs.

1. While a shard builds each chunk of its part (`shard.cpp:2804-2830`), it feeds the chunk's body bytes, in file
   order, to a running digest before the chunk is submitted. The bytes are already in memory there; no second pass
   over the file.
2. `CheckpointResult` returns it; `Manifest::Part` gains `digest` beside `objects` and `bytes`.
3. `scan_part` already reads the whole part into memory (`storage.cpp:946`); it digests the body in the same loop
   and refuses (`storage_fatal`, as today's count mismatch) if the digest, the object count or **`bytes`** (file size
   = 4096 + `bytes`) differs. No second file read.
4. Refuse a manifest whose `seq` is not the superblock's `active_ckpt` before using it, at both reads: the main one
   (`engine.cpp:1214`) and the early cluster remap read (`engine.cpp:1044`). This closes case 11's mix-up.

What it closes: cases 1, 2, 5 and 9 refuse, because each part's body differs from the bytes the manifest digested.
What the digest is: **one part-level check**, not independent evidence per record. With a 32-bit digest (CRC32C) a
changed body passes with probability about 2^-32 per part; a 64-bit digest (the build already links xxHash) makes that
2^-64. The width is part of the format choice, which stays with cody. Seeding needs no change: the standby receives the
manifest with the digest and its recovery checks the parts it received.

**A seq is not unique across attempts.** A checkpoint interrupted before its superblock switch leaves `ckpt/<N>/`
unpublished, and the next attempt uses the same `N` again (`seq = active_ckpt + 1`, `engine.cpp:1734`), truncating
and rewriting the same part paths. A lost write in the retry can therefore leave the earlier attempt's records under
a header that is valid for `N`, so neither the header nor a per-record seq (F-2) would catch it. The retry's manifest
digest does: the manifest is written after every part of the retry, from the bytes the retry wrote. If a lost rename
left the earlier attempt's manifest in place instead, its digests do not match the retry's parts, which also refuses.
A stale manifest together with stale parts from the same earlier attempt is two faults, out of budget (INF).

What it changes: the manifest layout (one digest per part), so a format bump. The manifest carries the shared
`kFormatVersion` (`storage.cpp:683`), already 2 on main since D02-1; F-1 would need 3, or a manifest-only version,
with the same no-carry-forward rule D02-1 used for v1 directories (`AFR_D02_END_OF_LOG_DESIGN.md` 5.2). Format and
digest choice need cody's explicit yes (project rule).

Alternatives considered and not recommended:

- **F-1b, a CRC32C chain of the records' own CRCs** (rev 1's proposal). Cheaper by a little, but it trusts each
  record's CRC as its content digest, so its coverage is weaker than digesting the bytes, and it has no advantage once
  the digest runs in the existing write and read loops.
- **F-2, checkpoint seq or nonce in every IMAGE record.** Changes the record format shared with the WAL, costs 8 bytes
  per object, still needs the count check for dropped records, and with a seq it misses the same-seq retry above.
- **F-3, a digest trailer in the part file.** The trailer is written last and can itself be lost or stale; binding it
  needs the manifest anyway. F-1 with one more write.

Residuals with F-1: a whole older checkpoint restored together with an older superblock (file-level rollback, FM-8
and R-23, open); two media faults (out of budget); the Rust core, which needs the same rule when it gets checkpoints.

## 7. Not run, unresolved

- Physical reachability on a real file system: whether ext4 or XFS place a new part on blocks freed by an older one
  at matching offsets, and a lost-write injection on a part (dm-flakey `drop_writes` or dm-log-writes replay) with a
  known acknowledged history. Possible on the hosted `durability.yml` VM workflow; not authorized here.
- How often layouts match across checkpoints (walk order `map_.for_each`, object set changes, mixed-size types), and how often a new part reuses an older part's freed blocks at the same offsets.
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

## 9. Fix as built (F-1, format 3)

cody chose format 3 with a 64-bit digest (decision card, 2026-12-24 19:11 UTC).

- Each shard feeds every IMAGE record to an XXH3-64 state as it encodes it into a chunk; the result goes into
  `Manifest::Part::digest`. `kFormatVersion` is 3 in both engines (Rust has no checkpoints, so only the number
  changes there; the cross-engine tests still read each other's superblock and WAL). Format-2 directories are
  refused, with no carry-forward, as D02-1 did for format 1.
- `scan_part` refuses a part whose body is not `bytes` long or whose XXH3-64 is not `digest` before any record is
  delivered, and one whose record count is not `objects` after delivering its records; every caller then refuses
  (recovery aborts, `lease_high_water` throws).
- `read_manifest(dir, seq)` returns nothing when the manifest's own `seq` is not the one asked for, so all four reads
  (`engine.cpp` remap check and start, `seed.cpp`, `lease_high_water`) refuse case 11.
- Seeding is unchanged: the standby receives the manifest with its digests and its own recovery checks every part
  before serving (Duet N-2, verifying on the primary before sending, is not built: a mismatch there would either stop
  a serving primary or need a new seed status, and the standby already refuses).

`tests/test_ckpt_stale.cpp`: intact control; cases 1, 2, 5 and 11; a manifest `bytes` that disagrees with an intact
part. Removing the seq check, the size check or the digest check each makes its cases fail. Case 9 is case 1 on two
parts and each part is checked on its own. A retried checkpoint reusing its seq (section 6) is covered by the same
check, since the manifest digests the bytes the retry wrote; it has no dedicated test.

`repro.cpp` on this head: every case 1 to 11 refuses. Case 4, which recovered correctly before because the WAL
above B's start rewrote X, now refuses too: a part that is not the one the manifest names is damage, whatever the WAL
would repair. Cases 6, 7, 8 and 10 now name the manifest mismatch instead of the count or the record.

Residuals: a whole older checkpoint restored with its superblock (FM-8, R-23); two faults; a collision of a
64-bit digest (about 2^-64 per stale part).
