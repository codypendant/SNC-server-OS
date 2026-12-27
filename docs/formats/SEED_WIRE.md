# Seeding a standby, SNCSEED4

One TCP connection to the primary's seed port copies its active checkpoint. The rest of the state then comes over
[replication](REPLICATION_WIRE.md).

## Request, 32 bytes, standby to primary

| Offset | Type | Field |
|---|---|---|
| 0 | 8 | `SNCSEED4` |
| 8 | 16 | space UUID, all zero = any |
| 24 | u64 | lease authority the standby names, 0 = none |

## Header, 80 bytes, primary to standby

| Offset | Type | Field |
|---|---|---|
| 0 | 8 | `SNCSEED4` |
| 8 | u32 | status: 0 accepted, 1 another space, 2 no checkpoint, 3 not yet: ask again (after 200 ms), 4 another lease authority |
| 12 | u32 | number of files |
| 16 | 16 | space UUID |
| 32 | u64 | checkpoint sequence |
| 40 | u64 | `next_lease` for the standby's superblock |
| 48 | u64 | term |
| 56 | 16 | history ID |
| 72 | u64 | lease authority the primary names |

A refusal sends no files.

## Files

For each, in any order: u32 name length (1..255), u32 zero, u64 size, the name without `/`, the bytes. They are the
files of `ckpt/<sequence>/` ([CHECKPOINT.md](CHECKPOINT.md)).

When all are written and synced the standby writes `history`, `lease_authority` and a superblock of generation 1 that
names the checkpoint, in that order, so a crash before the last leaves an unseeded directory. Then it sends one byte, `01`.
