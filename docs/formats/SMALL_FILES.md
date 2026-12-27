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

`SNCIOF01`, u32 CRC of those 8 bytes. It says that every process that has written this directory locked its ring-written
files as below. If `wal/` or `ckpt/` holds a file and `io_fence` is missing, the start is refused unless
`--io-fence-adopt` is given. A damaged file always refuses.

## Locks

Both are `flock(LOCK_EX)`. The data directory holds no lock file. (Only a `--links-generation-file` named on the command
line has one beside it, `<path>.lock`, locked for as long as the engine runs.)

- **The directory.** A running engine holds a lock on the data directory itself, opened with `O_RDONLY | O_DIRECTORY`. It
  is taken without waiting, before recovery reads or writes anything; a held lock refuses the start ("in use by another
  engine"). It is kept until the engine has stopped or the process has ended. Only a program that locks this same
  directory is kept out: a lock on a file inside it excludes nobody.
- **Ring-written files.** Each WAL segment, `spare.tmp` and checkpoint part is locked by the process that creates it,
  on the descriptor it writes through, before the first write. It is never unlocked, only closed, so after a kill the
  lock lasts as long as any of the dead process's writes. A start that holds the directory's lock then takes and drops
  the lock of every file under `wal/` and `ckpt/` before it reads them. It waits for them, 120 s in total, then refuses.

## links_generation, 24 bytes

u32 `0x47434E53` (`SNCG`), u32 version 1, u64 generation, u32 CRC of the first 16 bytes, u32 zero. A node in a cluster
adds 1 at each start, so that other groups can tell its runs apart. A cluster node refuses the start if
its directory has state but not this file (unless `--links-generation-min` gives a floor), or if the file is damaged.
