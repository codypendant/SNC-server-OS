# Write-ahead log

## Files

`wal/s<NNN>/<first_lsn>.wal`: stream (shard) number in 3 decimal digits, first LSN in 16 lowercase hex digits.
`wal/s<NNN>/spare.tmp` is a prepared segment not in use yet, never read as log. C++ writes its header before it renames
it, Rust after. So a start gives a spare with a valid header the name it asks for, and refuses if a segment has that
name, if the header is for another stream, space or format, or if there is no header but data behind its block. Any other
name in `wal/` or in a stream's directory refuses the start.

A segment is made at full size (64 MiB by default) and filled with zeros. The vectors hold only the written part.

## Header block, 4096 bytes

| Offset | Type | Field |
|---|---|---|
| 0 | 8 | magic `SNCWAL01` |
| 8 | u16 | format = 3 |
| 10 | u16 | stream |
| 12 | u32 | CRC of bytes 0..47 with this field zero |
| 16 | u64 | nonce: random, not zero, new for each segment |
| 24 | u64 | first LSN, equal to the file name |
| 32 | 16 | space UUID |
| 48 | 4048 | zero |

## Record

A 56-byte header, the payload, then zeros to a multiple of 8.

| Offset | Type | Field |
|---|---|---|
| 0 | u32 | CRC of bytes `[4, total_len)` |
| 4 | u32 | `total_len` = `56 + payload_len`, rounded up to 8 |
| 8 | u64 | LSN: per stream, from 1, one more for each record |
| 16 | u16 | type: 1 CREATE, 2 UPDATE, 3 DELETE, 5 IMAGE (checkpoint parts only), 6 FRAME |
| 18 | u16 | flags: bit 0 = the next record belongs to the same group |
| 20 | u32 | type ID |
| 24 | 16 | ObjectID |
| 40 | u64 | the object's version after this record |
| 48 | u16 | schema version of the payload |
| 50 | u16 | zero |
| 52 | u32 | `payload_len`: 0 for DELETE, at most 1 MiB |

CREATE and UPDATE carry the object's whole payload after the operation ([PAYLOADS.md](PAYLOADS.md)).

**Group.** The records of one operation that must appear together or not at all: every record but the last has flag
bit 0. A sequenced operation is a group: its session's record, then the object's. An operation that sends a follow-up
to another object also has one here, because the follow-up waits in the sender's outbox, inside its payload. A group
lies in one flush.

## Frame, 72 bytes

A record of type 6 that names the flush it encloses. It has no LSN of its own.

| Offset | Type | Field |
|---|---|---|
| 0 | u32 | CRC of bytes `[4, 72)` |
| 4 | u32 | 72 |
| 8 | u64 | first LSN of the flush |
| 16 | u16 | 6 |
| 18 | 34 | zero |
| 52 | u32 | 16 |
| 56 | u64 | last LSN of the flush |
| 64 | u64 | the segment's nonce |

## Flush

At a block boundary: frame, whole records, the same frame again, zeros to the next block boundary. It is synced before
any of its records is acknowledged, and the next flush starts where it ends. One flush is in flight per stream. The
first flush starts at offset 4096.

## Reading a segment

Start at offset 4096, expecting the LSN after the previous segment's last record. The first segment read has no
previous one: its first record's LSN is taken as it is. At each position:

1. A valid record (length, type and CRC) with the expected LSN is part of the log. With another LSN, the log ends.
2. A valid frame is skipped.
3. A block boundary followed by a whole zero block ends the log.
4. If the rest of the block is zero, continue at the next block.
5. Anything else ends the log, torn.

A group lies in one flush, and so in one segment: a writer never splits it, and a reader does not check that. A group
whose last record was not reached is dropped whole. Its LSNs are then holes: the records existed and were never
acknowledged, and a new history ID is taken ([SMALL_FILES.md](SMALL_FILES.md)).

**Lost flush.** With the log ended at expected LSN `e`, search the whole segment from offset 4096 in steps of 8 for a
valid frame with this segment's nonce, last LSN not below its first, and first LSN above `e`. One was only written
after everything before it was durable, so records are missing: refuse the start.

**Data behind the last flush** (rule C, [RUST_STAGE2_DESIGN.md](../RUST_STAGE2_DESIGN.md) section 2; Rust, and C++ once
S2-3 is built). From where reading stopped, search in steps of 8 for the first valid frame with this segment's nonce and
first LSN ≤ `e` ≤ last LSN: the closing frame of the flush the log ended in. If there is a second such frame, or a byte
after the block in which the first one ends is not zero, a later flush had begun: refuse the start. `e` counts the records of a dropped group.

## Reading a stream

- Read segments in order of first LSN. Each must start at the LSN after the previous one's last record; a gap refuses.
  The first record must not be above `start_lsn`.
- With a checkpoint, every stream its manifest lists has a segment that begins at or before `start_lsn`: else refuse
  (rule E, [RUST_STAGE2_DESIGN.md](../RUST_STAGE2_DESIGN.md) section 3; Rust, and C++ once S2-3 is built). A stream it
  does not list is removed at start, after a check that the checkpoint and its log know all of it (rule L, section 4;
  Rust, and C++ once S2-4 is built; until then C++ refuses such a stream).
- The log must reach `start_lsn - 1`, records of a dropped group included: else refuse. A checkpoint counts only once
  everything before its start is durable, so an earlier end is a loss. (Rust, and C++ once S2-3 is built. C++ waits only
  for the records its images hold, so a crash of C++ can leave an unacknowledged delete missing there. Rust then refuses,
  because it looks like a loss: RUST_STAGE2_DESIGN.md section 3.)
- A segment is deleted only when a checkpoint that begins at or after the first LSN of the next segment counts, and only
  if that next one has a valid header.
- Records below the checkpoint's `start_lsn` are skipped. A segment is not read at all if a later one starts at or
  below `start_lsn`.
- The newest segment may be empty or all zero (a crash while making it): ignore it. Any other bad header refuses, and
  one that is valid except for its format refuses by naming the format.

## Applying records

CREATE, UPDATE and IMAGE install the payload if the object is absent or has a lower version. DELETE removes the object
if its version is lower. Every shard's stream is applied, whatever shard count wrote it.
