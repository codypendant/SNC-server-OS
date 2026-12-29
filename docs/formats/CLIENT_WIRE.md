# Client protocol, version 0

TCP. Shard `i` listens on the base port plus `i`. Any shard takes any request and forwards it if another shard owns the
object. A client may send many requests without waiting; answers come in any order and are matched by request ID.

## Request: 48-byte header, then the body

| Offset | Type | Field |
|---|---|---|
| 0 | u32 | length of header and body |
| 4 | u8 | kind |
| 5 | u8 | flags: 1 = an answer that is not durable yet will do, 2 = answer once applied, 4 = sequenced |
| 6 | u16 | zero |
| 8 | u32 | op ID; `CREATE`: type ID; `INDEX`: index ID |
| 12 | u32 | zero |
| 16 | u64 | request ID, echoed |
| 24 | 16 | target ObjectID |
| 40 | u64 | expected version, 0 = any |

A length below 48 or above 48 + 65,536 closes the connection.

## Response: 48-byte header, then the body

| Offset | Type | Field |
|---|---|---|
| 0 | u32 | length of header and body |
| 4 | u8 | 16 |
| 5 | u8 | flags: 1 = the state it answers from is durable, 2 = another shard owns the target, 4 = answered from the session |
| 6 | u16 | status |
| 8 | u16 | app code, with status `APP` |
| 10 | u16 | shard that owns the ID |
| 12 | u32 | epoch of the slot map used |
| 16 | u64 | request ID |
| 24 | 16 | the target; `CREATE`, `OPEN`: the new ID |
| 40 | u64 | the object's version |

## Kinds

| Kind | Name | Request body | Response body |
|---|---|---|---|
| 1 | EXEC | the op's arguments | the op's result ([PAYLOADS.md](PAYLOADS.md)) |
| 2 | CREATE | arguments; a target that is not null asks for an ID on the shard that owns the target | none |
| 3 | DELETE | none | none |
| 4 | TOPOLOGY | none | u32 map epoch, u16 shards, u16 zero, u16 × 4096 owner of each slot |
| 5 | CLUSTER | none | below |
| 6 | INDEX | u32 most results (1..4096), u32 zero, key (at most 256 bytes) | ObjectIDs, 16 bytes each |
| 7 | OPEN | none, no flags | none: the ID is a new session |

Any other kind answers `BAD_ARGS`.

**Sequenced** (flag 4; EXEC, CREATE and DELETE): the body starts with ObjectID session and u64 sequence, from 1, then
the arguments. The session must have been opened on the shard that gets the request, and that shard must own the target.
The last sequence sent again answers the stored status, ID and version, with response flag 4 and no body; with another
request than the first time it answers `BAD_ARGS` without flag 4, and nothing runs. An older one answers `REPLAYED_OLD`,
a session the shard does not hold `SESSION_EXPIRED`, a target of another shard `NOT_OWNER`, sequence 0 or a null session
`BAD_ARGS`. `OVERLOADED` with response flag 4 means: applied before, ask again with the same sequence.

**INDEX** answers for the slots this node serves, from all its shards, from durable state. `OPEN` and `INDEX` cannot be
sequenced.

## CLUSTER body

| Offset | Type | Field |
|---|---|---|
| 0 | u32 | map check, below |
| 4 | u16 | groups, 0 = not in a cluster |
| 6 | u16 | this node's group |
| 8 | u64 | placement epoch |
| 16 | u16 | members |
| 18 | 6 | zero |
| 24 | 4096 | u8 for each slot: the group that owns it |
| 4120 | 72 each | members, by group: host (64 bytes, ends with a zero byte), u16 client port, u16 shards, u16 group, u16 zero |

Map check: `h = XXH64(the 4096 slot bytes, then each group's u16 shard count)`, then the low 32 bits of `h xor (h >> 32)`.

## Status

| | | | |
|---|---|---|---|
| 0 OK | 1 NOT_FOUND | 2 TYPE_MISMATCH | 3 UNKNOWN_OP |
| 4 BAD_ARGS | 5 VERSION_CONFLICT | 6 APP | 7 TOO_LARGE |
| 8 NO_MEMORY | 9 OVERLOADED | 10 SHUTTING_DOWN | 11 STANDBY |
| 12 STALE | 13 REPLAYED_OLD | 14 NOT_OWNER | 15 WRONG_NODE |
| 16 MOVED | 17 FENCED | 18 MIGRATING | 19 LINEAGE |
| 20 SESSION_EXPIRED | | | |

`MOVED` (another group owns the slot) and `MIGRATING` (the slot is between groups) have a 16-byte body: u64 placement
epoch, u16 group to ask, 6 zero bytes.
