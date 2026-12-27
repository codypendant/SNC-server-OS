# ObjectID, leases and slots

## ObjectID, 16 bytes

| Offset | Type | Field |
|---|---|---|
| 0 | u64 | `hi`: bits 63..56 = ID format, `0x01`; bits 55..0 = mint lease |
| 8 | u64 | `lo`: sequence within the lease, from 1 |

All zero is the null ID. Text form: `hi` as 16 lowercase hex digits, `-`, `lo` as 16 lowercase hex digits (33
characters). A parser refuses every other form, uppercase included. The bytes and the text of one ID differ in order,
because the bytes are little-endian.

## Leases

A lease is one shard's right to mint sequences 1, 2, 3 and so on. An ID is never minted twice, so a lease is used by
one shard of one process run only. Its number is made durable before the first ID under it leaves the process.

| Lease | Meaning |
|---|---|
| 0 | reserved |
| 1 .. 2^32 - 1 | counted by the superblock's `next_lease` in a space without lease blocks |
| 2^32 and up | granted by the lease authority in blocks `[lo, hi)` ([WITNESS.md](WITNESS.md), `LEASES`); a node takes 65,536 |
| 2^56 - 1 | the largest lease |

## Slot

`hash = XXH3-64(the 16 bytes)`; `slot = hash >> 52`, which gives 0 .. 4095.

A slot map has an epoch (u32), a shard count and `owner[4096]` (u16 each). The default map is
`owner[slot] = slot mod n_shards` with epoch 1.
