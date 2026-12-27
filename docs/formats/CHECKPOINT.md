# Checkpoint

Checkpoint `C` is the directory `ckpt/<C>/`, 16 lowercase hex digits, with one `part-<NNN>.ckpt` per stream and one
`manifest`. It exists only once the superblock's active checkpoint names it. Order: parts written and synced, the
directory synced, manifest written to a temporary name, synced and renamed, the superblock written.

## Part

A header block as in [WAL.md](WAL.md), with magic `SNCCKP01`, the checkpoint's sequence at offset 16 and the stream's
`start_lsn` at offset 24. Then IMAGE records back to back, no frames and no block padding, to the end of the file. An
image's `lsn` is the LSN of the last WAL record that changed the object. The record's flags are zero.

A reader checks the header, the body's size and digest against the manifest, that every record is a valid IMAGE, and
their number.

## Manifest

Fields follow each other without padding.

| Type | Field |
|---|---|
| 8 | magic `SNCMANI1` |
| u16 | format = 3 |
| u64 | sequence, equal to the directory's name |
| 16 | space UUID |
| u16 | number of shards |
| u32 | slot map: epoch |
| u16 | slot map: number of shards |
| u16 × 4096 | slot map: owner of each slot |
| u32 | number of streams |
| u64 each | `start_lsn` of each stream: replay its WAL from here |
| u32 | number of types |
| each: u32, u16, u16, bytes | type ID, schema version, name length, name |
| u32 | number of parts |
| each: u16, u64, u64, u64 | stream, objects, body bytes, body digest |
| u32 | CRC of all bytes before it |

The body is the part without its header block; its digest is XXH3-64. Nothing follows the last CRC. Recovery refuses if
the type list differs from the types the program has.
