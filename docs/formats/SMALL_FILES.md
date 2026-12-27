# Small files in a data directory

Each is replaced whole: written to a temporary name (`*.tmp`), synced, renamed, and the directory synced. A leftover
temporary file means nothing.

| File | Bytes |
|---|---|
| `role` | exactly `primary\n` or `standby\n`; anything else refuses the start |
| `history` | below |
| `lease_authority` | below |
| `io_fence` | below |
| `links_generation` | below |
| `node` | the node's ID in decimal, `\n` |
| `placement` | the newest placement line this node has seen ([WITNESS.md](WITNESS.md)), `\n` |
| `ha-hold` | `conflict with the standby: <text>\n`. With witnesses its presence alone stops the start, exit code 8, until someone removes it |
| `lock` | empty; a running process holds an exclusive `flock` on it |

## history

Which line of WAL this directory continues. A standby refuses a primary of another history.

| Offset | Type | Field |
|---|---|---|
| 0 | 8 | magic `SNCHIST1` |
| 8 | 16 | history ID, random |
| 24 | u32 | `n`, at most 65,536 |
| 28 | u32 | zero |
| 32 | u64 × n | for each stream, the last LSN that was dropped as a hole and already answered with a new history; 0 = none |
| 32 + 8n | u32 | CRC of all bytes before it |

A seeded standby writes `n = 0` with its primary's history ID.

## lease_authority, 20 bytes

`SNCAUTH1`, u64 authority ID (not zero), u32 CRC of the first 16 bytes. The directory's own record of the authority the
superblock names at offset 80, kept apart so that losing one does not lose both.

## io_fence, 12 bytes

`SNCIOF01`, u32 CRC of those 8 bytes. It says that every process that ever opened the directory stops its I/O before
the lock is released. If `wal/` or `ckpt/` holds a file and `io_fence` is missing, the start is refused unless
`--io-fence-adopt` is given. A damaged file always refuses.

## links_generation, 24 bytes

u32 `0x47434E53` (`SNCG`), u32 version 1, u64 generation, u32 CRC of the first 16 bytes, u32 zero. A node in a cluster
adds 1 at each start, so that other groups can tell its runs apart. A cluster node refuses the start if
its directory has state but not this file (unless `--links-generation-min` gives a floor), or if the file is damaged.
