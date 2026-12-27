# Replication, SNCREPL6

One TCP connection per shard. The standby listens on its base port plus the shard number; the primary connects, sends
Hello, waits for HelloAck, then sends frames. The standby sends Acks.

## Hello, 64 bytes, primary to standby

| Offset | Type | Field |
|---|---|---|
| 0 | 8 | `SNCREPL6` |
| 8 | 16 | space UUID |
| 24 | u16 | shard |
| 26 | u16 | number of shards |
| 28 | u32 | slot map check: `CRC(owner, u16 × 4096, seed = shards + epoch - 1)` |
| 32 | u64 | the primary's term |
| 40 | 16 | history ID |
| 56 | u64 | lease authority the primary names, 0 = none |

## HelloAck, 32 bytes, standby to primary

| Offset | Type | Field |
|---|---|---|
| 0 | 8 | `SNCREPL6` |
| 8 | u32 | status |
| 12 | u32 | CRC field of the standby's record `next LSN - 1`, 0 = unknown |
| 16 | u64 | next LSN: the first record the standby lacks; all before it is durable there |
| 24 | u64 | lease authority the standby names, 0 = none |

| Status | Why, in the order checked |
|---|---|
| 0 | accepted |
| 1 | another magic, space, shard, shard count or slot map |
| 3 | an older term than the standby knows; the primary is fenced and stops |
| 1 | a term above 2^64 - 2 |
| 1 | this standby is itself fenced or promoted |
| 5 | another lease authority |
| 4 | another history: the standby must be seeded again |

A term newer than the standby's passes all these checks first. Status 0 then follows only when the standby has stored
that term in its superblock and all its shards have closed their links to the older primary (AFR-R-60).

Every refusal fills in all the fields, then closes the connection. A first 8 bytes that is not the magic is answered at
once with status 1. A primary compares the CRC with its own record at that LSN; a difference means the logs diverged.

## Frames, primary to standby: 24-byte header, then the records

| Offset | Type | Field |
|---|---|---|
| 0 | u32 | bytes that follow the header; 0 unless kind 0 |
| 4 | u32 | kind |
| 8 | u64 | `a` |
| 16 | u64 | `b` |

| Kind | Name | `a` | `b` |
|---|---|---|---|
| 0 | records | first LSN | last LSN |
| 1 | read lease granted | the Ack's `lease_ts`, echoed | 0 |
| 2 | ping | the primary's `CLOCK_BOOTTIME` in nanoseconds | 0 |
| 3 | proven: this standby holds all that is acknowledged | durable LSN | term |

Records are WAL records as written ([WAL.md](WAL.md)), back to back, without frames or padding between flushes. A group
is never split over two messages. The standby writes them to its own WAL under the same LSNs.

## Ack, 32 bytes, standby to primary

| Offset | Type | Field |
|---|---|---|
| 0 | u64 | durable LSN |
| 8 | u64 | the standby's clock when it asks for a read lease, 0 = no request |
| 16 | u64 | read lease length asked, nanoseconds |
| 24 | u64 | the ping's `a` this answers, 0 = none |

**Primary lease.** The primary pings every 250 ms. A standby that gets a ping will not be promoted for 1 s on its own
clock, and answers at once. The primary serves until 0.9 s after the ping time that was answered.
