# WAL and superblock format, versions 1 and 2, in bytes

**Format 3, which both engines write today, is specified in `docs/formats/`, with byte vectors in `tests/vectors/`.** This
document stays as the record of formats 1 and 2.

Status: **AS-BUILT**, written 2026-12-10 for the Rust core (`rust/`). It describes the bytes the C++ engine writes
today (`include/snc/wal_format.h`, `src/core/storage.cpp`) and the subset the Rust core reads and writes, so that a
second implementation does not depend on either language's struct layout (`docs/CORE_CONTRACTS.md` section 1,
"Upgrade": durable formats specified in bytes before a second implementation exists). It decides nothing: the
storage-format direction (D-06) and the open durability items (D-02, R-23, O-FLOOR) may replace parts of it.
Evidence that both implementations agree: `rust/tests/differential.rs` decodes the C++ engine's WAL with the Rust
reader and compares every object with what the C++ engine recovers; `rust/tests/cross_engine.rs` (with
`tests/xengine.cpp`) has each engine read the other's format-2 superblock and WAL to the same records and refuse the
other's log with a lost middle flush.

**Format 2 (AFR-D-02, `docs/AFR_D02_END_OF_LOG_DESIGN.md` 5.1; owner decision D02-1).** Everything below holds, with
`format = 2` in the superblock, segment, checkpoint-part and manifest headers, and these additions:
- A WAL segment header's `seq` field (offset 16), 0 in version 1, holds the segment's random nonzero 64-bit nonce.
- Every flush (C++ and Rust) opens and closes with a **frame**: a 72-byte record, `rec_type = 6`, `lsn` = the flush's first LSN,
  `flags`, `type_id`, `id`, `version`, `schema_ver` zero, `payload_len = 16`, payload = the flush's last LSN then the
  segment nonce, CRC as for any record. The opening frame starts the flush's first block; the closing frame follows its
  last record. A frame takes no LSN; readers skip it, and replication never ships one.
- Recovery refuses ("acknowledged WAL records missing from LSN e") when, past the end of the log at LSN `e`, the
  segment holds a valid frame with its nonce whose first LSN is above `e`.
- A file of another format, valid in every other respect, refuses the start by name. Format-1 directories are not
  carried forward.
- **Four-slot superblock (D02-4).** `superblock.a` and `superblock.b` are each `2 × M` bytes, `M` = 8 KiB + 4 MiB,
  with an 8 KiB slot at offsets 0 and `M`. Generation `g` is written to slot `g mod 2` of both files. The newest valid
  generation wins; two valid copies of one generation that differ refuse; once any slot is valid, a missing file or
  one of the wrong size refuses. A 4 KiB one-copy file with a valid format-2 block (an interim build) refuses by name.
  A slot holds the block below, zero-padded to 8 KiB, its CRC over the whole 8 KiB. The version-1 superblock section
  below describes the field layout only.

All integers are little-endian. CRC is CRC-32C (Castagnoli, reflected polynomial `0x82F63B78`, initial value and
final XOR `0xFFFFFFFF`; `crc32c("123456789") = 0xE3069283`). `BLOCK` = 4096.

## Files

| Path | Content |
|---|---|
| `superblock.a`, `superblock.b` | one superblock block each |
| `wal/s<NNN>/<first_lsn>.wal` | stream `NNN` (3 decimal digits), segment whose first record has `first_lsn` (16 lowercase hex digits) |
| `wal/s<NNN>/spare.tmp` | C++ only: a pre-made segment not yet in use; not a segment |
| `ckpt/`, `role`, others | C++ only; not read by the Rust core (it refuses a superblock naming a checkpoint) |

## Superblock (one 4096-byte block)

| Offset | Size | Field |
|---|---|---|
| 0 | 8 | magic `SNCSUPR1` |
| 8 | 2 | format = 1 |
| 10 | 2 | flags (C++: bit 0 = role tracked). Rust writes 0 and ignores it |
| 12 | 4 | CRC over the whole block with this field zero |
| 16 | 8 | generation |
| 24 | 16 | space UUID |
| 40 | 8 | next mint lease |
| 48 | 8 | active checkpoint sequence, 0 = none |
| 56 | 8 | HA term (C++). Rust writes 0 and ignores it |
| 64 | 16 | mint lease block `[lo, hi)` (C++). Rust writes 0 and ignores it |
| 80 | 4016 | zero |

The copy written is `superblock.b` for an odd generation and `superblock.a` for an even one, so a write never
overwrites the active copy (spec C6). The valid copy (magic, format, CRC) with the higher generation wins.

## Segment

A segment starts with a 4096-byte header block; records follow from offset 4096.

| Offset | Size | Field |
|---|---|---|
| 0 | 8 | magic `SNCWAL01` (checkpoint parts: `SNCCKP01`) |
| 8 | 2 | format = 1 |
| 10 | 2 | stream |
| 12 | 4 | CRC over these 48 bytes with this field zero |
| 16 | 8 | WAL: 0. Checkpoint part: checkpoint sequence |
| 24 | 8 | first LSN (must equal the file name) |
| 32 | 16 | space UUID |
| 48 | 4048 | zero |

## Record (56-byte header, then the payload, zero-padded to a multiple of 8)

| Offset | Size | Field |
|---|---|---|
| 0 | 4 | CRC over bytes `[4, total_len)` |
| 4 | 4 | `total_len` = `(56 + payload_len + 7) & ~7` |
| 8 | 8 | LSN: per stream, from 1, +1 per record |
| 16 | 2 | type: 1 CREATE, 2 UPDATE, 3 DELETE, 5 IMAGE (checkpoint parts only) |
| 18 | 2 | flags: bit 0 = the next record belongs to the same atomic group (C++ only; Rust refuses any flag) |
| 20 | 4 | type id |
| 24 | 16 | ObjectID: `hi` then `lo` |
| 40 | 8 | object version after this record |
| 48 | 2 | schema version |
| 50 | 2 | zero |
| 52 | 4 | `payload_len` (0 for DELETE); CREATE and UPDATE carry the whole payload after the op |

## Writing and reading rules

- A flush writes whole records from a block boundary, zero-pads to the next block boundary and syncs before any of
  its records is acknowledged; the next flush starts at that boundary. Only one flush is in flight (C2).
- A reader walks a segment record by record from offset 4096. A record ends the segment if its CRC or length is
  invalid or its LSN is not the next one. An invalid position inside a block whose rest is zero is padding: the walk
  continues at the next block. A zero block, or anything else, ends the segment.
- The next segment must start at the LSN after the last valid record (C++ and Rust both refuse a gap).
- **Rust only, a proposal for C4:** the Rust writer writes at most `MAX_FLUSH` (2 MiB) per flush and starts a new
  segment at every open, so a torn flush can only leave bytes within `MAX_FLUSH` after the end of the log. A valid
  record further on is corruption, and recovery refuses to start. The C++ reader does not check this (known gap:
  "mid-file WAL corruption drops acked writes"). Damage inside the last `MAX_FLUSH` of the newest segment still reads
  as a torn tail: UNRESOLVED until a durable watermark (D-02) exists.
