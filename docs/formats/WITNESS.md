# Witness lines, state file and the placement line

One TCP connection: one request line, one reply line, close. A node that waits 500 ms for the whole line gives up on it.
`KEEP 1` keeps the connection, only between members in TLS mode, as in [ADMIN.md](ADMIN.md). `NO <text>` refuses; the
text is for people unless a program is said here to read it.

## Machines

Each witness holds several named values, each a sequence of versions agreed one at a time by single-decree Paxos.

| Machine | Value (`-` = empty) |
|---|---|
| `ha/<group>` | `<space UUID> <term> <not ready> <primary>`: `not ready` is 1 or 0; `primary` is 0 or 1, the pair's slot |
| `placement` | a placement line |
| `leases` | `next <lease> id <16 hex> by <text>`: all leases below `next` are granted |

A ballot is `counter * 64 + witness index`; the counter is above the last one used and at least the wall clock in
milliseconds.

| Request | Reply |
|---|---|
| `READ m` | `STATE v value`; `STATE 0 -` for an unknown machine |
| `PREPARE m v ballot v-1 value` (the value chosen before) | `PROMISE accepted-ballot accepted-v value` |
| `ACCEPT m v ballot v value` | `ACCEPTED` |
| `COMMIT m v value` | `OK` |

`PREPARE` and `ACCEPT` also answer `NACK ballot` (a higher one is promised), `LATE v value` (already chosen) or
`NO behind`. The value runs to the end of the line, spaces included.

## State file

Text, rewritten whole before any reply that depends on it. Four lines for each machine, in order of machine name:

```
chosen m v value
open m v
promised m ballot
accepted m ballot v value
```

`open` is the version being decided. In a file from before machines had names, `m` is missing on every line and stands
for `ha/0`; a file with both kinds refuses the start. Any line that does not parse refuses the start.

## Requests from nodes

| Request | Reply |
|---|---|
| `READY uuid term [group] after=v` | `OK v=n`: ready is recorded at version `n`. Only if no not-ready was recorded after `v` |
| `NOTREADY uuid term [group] after=v` | `OK v=n`; `NO ready since v=n` if ready was recorded after `v` |
| `DEGRADE uuid term [group] after=v` | `OK`: the primary may go on alone |
| `SYNCED ...` | always `NO` |
| `SLOT uuid host:port [group]` | `SLOT version uuid term primary not-ready slot host:port host:port`; `slot` is the asker's place in the pair |
| `PLACEMENT GET` | `MAP line`, the newest that a majority reports as chosen; `NONE` |
| `PLACEMENT SYNC` | `STATE version line`, the newest chosen. `PLACEMENT SYNC MOVE` is the same |
| `PLACEMENT INIT line` | `OK` if there was none or it is the same |
| `PLACEMENT CAS version line` | `OK` if the version was the newest; `NO version n` if not |
| `LEASES ID` | `ID authority` (hex) |
| `LEASES TAKE n` | `BLOCK lo hi authority`: `n` leases (1..2^32), `[lo, hi)`, that are the asker's alone. The first `LEASES` request ever makes the authority's ID |
| `HEALTH` | `OK cert_days=n`: days until its certificate ends, -1 without TLS |

Without `group` it is the group that has this space, else group 0. In the `SLOT` reply `primary` comes before `not-ready`; in the `ha` value it is last.

## Placement line

```
v1|v2 cluster=<32 hex> epoch=<n> nodes=<node>,... groups=<group>,... slots=<run>,... [move=<move>] [arrived=<arrival>,...]
```

| Part | Form |
|---|---|
| node | `id@host:admin port` |
| group | `shards/space UUID/member+member`; its number is its place in the list, from 0 |
| member | `node id:link port:client port` |
| run | `group*count`: the next `count` slots; the runs add up to 4096 |
| move | `id (16 hex):slot:from:to:epoch it commits at:prepared, sealed, staged or committed` |
| arrival | `slot:move id (hex):epoch`: the move that last gave the slot to its group. Slots ascend, no leading zeros, epoch not above the placement's. Only in `v2` |

Numbers are decimal unless marked. The first five keys are required; an unknown key, an unknown node or group, or a node
in two groups refuses the line. A `v2` line is always written back as `v2`.
