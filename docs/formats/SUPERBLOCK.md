# Superblock

## Files

`superblock.a` and `superblock.b` are each 8,404,992 bytes: two slots, at offsets 0 and 4,202,496 (8 KiB + 4 MiB). A
slot is 8192 bytes. Bytes between the slots mean nothing.

Generation `g` goes to slot `g mod 2` of **both** files: `superblock.a` is written and synced, then `superblock.b`. The
previous generation stays whole in the other slot.

## Slot, 8192 bytes

| Offset | Type | Field |
|---|---|---|
| 0 | 8 | magic `SNCSUPR1` |
| 8 | u16 | format = 3 |
| 10 | u16 | flags: bit 0 = the node's role is tracked, so a missing `role` file refuses the start |
| 12 | u32 | CRC of all 8192 bytes with this field zero |
| 16 | u64 | generation |
| 24 | 16 | space UUID |
| 40 | u64 | `next_lease`: the next mint lease to use |
| 48 | u64 | active checkpoint's sequence, 0 = none |
| 56 | u64 | the term stored by the last write, at most 2^64 - 2. A standby stores its primary's higher term before it accepts the link, so before it has caught up: the term does not say how much of that primary's data is here. Builds before AFR-R-60 did not store it |
| 64 | u64 | `lease_lo` |
| 72 | u64 | `lease_hi`: the node holds lease block `[lease_lo, lease_hi)`; 0 = no block |
| 80 | u64 | lease authority's ID, 0 = none known |
| 88 | 8104 | zero |

## Reading

1. A slot is valid if its magic, format and CRC are right. The valid slot with the highest generation, over all four, wins.
2. Refuse the start if two valid copies of one generation differ, if a slot is valid except for its format, or if one
   slot is valid while either file is missing or has the wrong size.
3. Refuse a 4096-byte file that starts with a valid block of the one-slot layout (CRC over 4096 bytes).
4. With no valid slot the directory is new, or damaged if it holds anything else.

A new space starts at generation 0 with `next_lease = 1`; the first write is generation 1. A seeded standby also
starts by writing generation 1.
