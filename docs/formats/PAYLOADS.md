# Object payloads and op arguments

Payloads are what WAL records, checkpoint images and slot moves carry. Type IDs below 256 are the engine's own.

## Account: type 256, schema 1, 200 bytes and its entries

| Offset | Type | Field |
|---|---|---|
| 0 | i64 | balance in cents |
| 8 | u64 | number of operations applied |
| 16 | u64 | created, nanoseconds, from the caller |
| 24 | u64 | updated, nanoseconds, from the caller |
| 32 | u8 | email length, 0..64 |
| 33 | u8 | name length, 0..96 |
| 34 | u16 | flags, zero |
| 36 | u16 | `n_out` |
| 38 | u16 | `n_in` |
| 40 | 64 | email, zero-padded |
| 104 | 96 | name, zero-padded |
| 200 | 32 × `n_out` | outbox: transfers whose credit is not settled |
| after it | 32 × `n_in` | inbox: credits answered and not yet forgotten |

Outbox entry: u64 sequence, i64 amount, ObjectID destination. Inbox entry: ObjectID source, u64 sequence, u8 result
(1 credited, 0 refused), 7 zero bytes. An account with entries cannot be deleted (app code 3).

## Session: type 1, schema 1, 48 bytes

| Offset | Type | Field |
|---|---|---|
| 0 | u64 | app code 1: hash of that operation's request, never 0. App code 0: 0 in a session opened by `OPEN`, else a client ID from before `OPEN` |
| 8 | u64 | last sequence applied, 0 = none |
| 16 | 16 | ObjectID of that operation's result |
| 32 | u64 | version of that result |
| 40 | u16 | its status |
| 42 | u16 | 1 if offset 0 holds a request hash, else 0. Not an app code: a stored operation has none |
| 44 | u32 | last used, seconds since 1970 |

The hash is XXH3-64 over 40 bytes: u32 1 for CREATE and 0 for EXEC, u32 type or op, ObjectID target (of a create: the
object it is placed near, or null), u64 expected version, u64 XXH3-64 of the arguments without the sequence prefix. A
result of 0 is stored as 1: builds from before this rule take 0 for a session without a hash and answer it unchecked.

## SlotState: type 2, schema 1, 40 bytes

One for each slot that has taken part in a move.

| Offset | Type | Field |
|---|---|---|
| 0 | u16 | slot |
| 2 | u8 | phase: 1 active, 2 sealed (moving away), 3 staged (moving here) |
| 3 | u8 | sealed: the phase before, 0 (none) or 1 |
| 4 | u16 | sealed: destination group; staged, active: source group |
| 6 | u16 | flags: bit 0 = the seal of `move` was undone |
| 8 | u64 | move ID |
| 16 | u64 | placement epoch the move commits at |
| 24 | u64 | sealed, staged: objects in the slot |
| 32 | u64 | sealed, staged: the slot's digest |

**Slot digest.** The sum, modulo 2^64, of one value for each object in the slot with type ID 256 or above:

```
crc = CRC(payload, seed = CRC(u32 type ID ‖ u16 schema version))
x = hash(ObjectID) xor (version * 0x9E3779B97F4A7C15) xor (crc << 17)
x ^= x >> 30;  x *= 0xBF58476D1CE4E5B9
x ^= x >> 27;  x *= 0x94D049BB133111EB
x ^= x >> 31
```

## Account operations

| Op | Name | Arguments | Result |
|---|---|---|---|
| 1001 | create | CreateArgs; sent as `CREATE` with type 256 | the ID |
| 1002 | get | none | the 200-byte account, without entries |
| 1003 | deposit | AmountArgs | BalanceResult |
| 1004 | withdraw | AmountArgs | BalanceResult |
| 1005 | set email | SetEmailArgs | none |
| 1006 | balance | none | BalanceResult |
| 1007 | delete | none; sent as `DELETE` | none |
| 1008 | transfer | TransferArgs | BalanceResult |
| 1009..1013 | credit, settle, forget, query, bounced | between objects; a client gets `BAD_ARGS` | |

| Structure | Fields in order |
|---|---|
| CreateArgs, 184 | i64 balance, u64 created, u8 email length, u8 name length, 6 zero, email 64, name 96 |
| AmountArgs, 16 | i64 amount, u64 now |
| SetEmailArgs, 80 | u64 now, u8 email length, email 64, 7 zero |
| TransferArgs, 32 | ObjectID destination, i64 amount, u64 now |
| BalanceResult, 16 | i64 balance, u64 operations |
| CreditArgs, 16 (1009) | u64 sequence, i64 amount |
| SettleArgs, 16 (1010) | u64 sequence, u64 code: 0 refused, 1 credited, 2 try again |
| SeqArgs, 8 (1011, 1012) | u64 sequence |

App codes, with status `APP`: 1 insufficient funds, 2 overflow, 3 not empty, 4 busy (too many open transfers).

The only secondary index a client can ask is 1, accounts by email.
