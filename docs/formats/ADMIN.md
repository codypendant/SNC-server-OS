# Admin port lines

One TCP connection: one request line, one reply line, close. A request must be complete within 500 ms and at most
64 KiB (a `MOVE` line may be longer). `NO <text>` refuses; `NO busy` asks to try again.

| Request | Reply |
|---|---|
| `HEALTH` | `key=value` pairs; answered without asking any shard. Starts `role=r term=t uuid=u epoch=e leases=lo-hi shards=n` |
| `STATUS` | `key=value` pairs, asked of the shards |
| `RESOURCES` | `key=value` pairs |
| `GAUGES [shard]` | `s<shard>.<name>=value` pairs; above 8 shards the shard is required |
| `AUDIT` | `AUDIT accounts total pending epoch held misrouted`: accounts served here, the sum of their balances, their outbox and inbox entries, placement epoch, follow-ups held back by a move, follow-ups that came to the wrong group |
| `AUDIT name` | as `AUDIT`, and writes `<ID> <balance>` lines to that file; needs `--audit-dir` |
| `PROMOTE` | `OK`; only on a standby without witnesses |
| `PROMOTE term uuid` | `OK`; from a witness |
| `PROMOTE FORCE term` | `OK`; from a person, without the proof below |
| `KEEP 1` | `OK keep`, then as below |

`role` is `p` primary, `n` primary without a standby, `s` standby, `f` fenced. A reader takes the keys it knows and
ignores the rest; programs may add keys. A witness reads `role`, `term`, `uuid` and `shards` of `HEALTH`. The vectors
list every key. `DEBUG` lines exist for tests only and are not part of the format.

`PROMOTE` refuses with one of: `NO not a standby`, `NO term T is not this node's term + 1`, `NO another space`,
`NO unproven: no primary of this term proved this standby in this process`, or the usage
`NO PROMOTE <term> <uuid>, or PROMOTE FORCE <term>`.

## Kept connection

After `KEEP 1` each request is `K <sequence> <line>` and its reply `<sequence> <reply>`, one at a time. 30 seconds
without a request closes it, and so does anything malformed.

## Slot moves

Numbers are decimal, except that `move` and `authority` are hex. `final` is 1 when the source is sealed, 0 before.

| Request | Reply |
|---|---|
| `MOVE ROLE` | `ROLE role epoch authority`; role `m` = being promoted |
| `MOVE REFRESH` | `OK epoch`, after reading the newest placement |
| `MOVE STATES` | `STATES n`, then n times ` slot:phase:flags:move:epoch:durable` |
| `MOVE INFO slot` | `INFO report` |
| `MOVE SEAL slot move to epoch authority=a` | `OK report`, or `NO status report` |
| `MOVE UNSEAL slot` | `OK report`, or `NO why` |
| `MOVE HAVE slot` | `HAVE list`, without payloads |
| `MOVE EXPORT slot move final list` (what the destination has) | `OBJS count digest authority=a list` (what it lacks) |
| `MOVE STAGE slot move from epoch authority=a final count digest list` | `OK report`, or `NO status report` |
| `MOVE ACTIVATE slot` | `OK report` if this group now serves the slot, else `NO report` |

`authority` in `SEAL` is the destination's and in `STAGE` the source's, as `ROLE` gave it.

A list is its number of objects, then for each ` id:version:type:schema:crc:payload`. The CRC is the `crc` of the
slot digest in [PAYLOADS.md](PAYLOADS.md): type ID, schema and payload. The payload is hex, `~` when empty, `-` when not sent.

A report is 12 fields and 4 tagged ones:
`phase group move epoch count digest durable serving map-group map-epoch live-count live-digest flags=f proof=w arrived=move:epoch authority=a`.
The first six and `flags` are the slot state ([PAYLOADS.md](PAYLOADS.md)); `durable` and `serving` are 1 or 0; the live
pair is the slot's present count and digest. `proof` says why the slot is served or not: `ok`, `foreign`, `sealed`,
`staged`, `missing`, `stale-map`.
