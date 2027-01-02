# Replication

cody picked replication as the step after cross-core batching (2026-10-13).
The goal is that losing the machine a space runs on loses no acknowledged
write. Today a durable acknowledgement means the write is on the local disk
(spec C2), and nothing survives that disk.

This note was written before the code; "As built" at the end says where
v1 differs. It follows the handoff's
"Later" list, where replication comes before a distributed directory and a
cluster object space. So this round is one primary and one standby, not a
cluster.

## Model

- **Roles.** One **primary** serves clients. One **standby** keeps a full
  copy of the space and serves nothing. Both run the same `Engine`; the
  standby's is started in replica mode.
- **Same shape.** The standby has the same shard count and slot map. Shard
  *i* on the standby owns the same slots as shard *i* on the primary, so
  replication is stream to stream: primary WAL stream *i* to standby shard
  *i*. A standby with a different shard count is out of scope. A
  change of the count starts a new history, so every standby must be
  seeded after it; an unseeded one, cleared or not, is refused. This
  needs a primary that changed its count under a build with this check
  (#721). If an older build changed it, upgrade the primary, then clear
  and seed every standby: an older primary still accepts an unseeded one,
  and two copies that both changed it there still match, even if one was
  behind.
- **What travels is the WAL.** Records are full post-op object images
  (spec §12) with their LSNs, types and group flags, byte for byte as the
  primary wrote them. Nothing is re-executed on the standby, so it needs no
  handlers to stay correct, only `install`, the same function recovery
  uses.

## Data path

```
primary shard i                              standby shard i
  op -> WAL append (LSN n)                     
  group commit: write to local disk  ──┐
                and send the same      │  TCP, port base+i
                records to the standby └────────────────> read records
                                                          install() each image
                                                          append to own WAL, same LSN
                                                          flush; when durable:
  replicated_lsn = n  <─────────────────────────────────  ack(n)
  durable completion when
  local_lsn >= n and replicated_lsn >= n
```

1. **Send at flush start.** When a shard's WAL stream starts a flush, it
   hands the same record bytes to the replication link, so the local
   write and the network send overlap. An op's records are always flushed
   together, so an atomic group (`kRecGroupNext`) never splits across
   sends.
2. **Standby apply.** The standby shard checks each record (CRC, LSN
   sequence) and installs it under the version rule. Then it appends it to
   its own WAL stream with the **same LSN and flags**. A new
   `WalStream::append_at` refuses an LSN other than the next one. The two
   logs are identical record for record. So the standby can checkpoint,
   truncate and recover on its own, exactly like a primary.
3. **Ack.** When the standby's WAL makes LSN *n* durable, it sends
   `ack(n)` back on the same connection.
4. **Durability rule.** Each primary shard tracks `replicated_lsn`. In
   **sync** mode, the default whenever a standby is configured, the point
   where a durable completion fires becomes `min(local durable,
   replicated)`. The existing `durable(lsn)` check and the deferred-waiter
   queue change in one place. Reads wait on the same rule, as they already
   do for local durability. In **async** mode, completions use local
   durability only and the standby's lag is reported in `ShardStats`.

## Catch-up and retention

- **Handshake.** On connect, the standby shard sends `(space uuid, stream,
  next_lsn)`, the first LSN it does not have. The primary refuses a
  different space or shard count.
- **From disk, then live.** If `next_lsn` is behind what the primary has
  sent live, the primary reads the gap from its own WAL files
  (`scan_stream`, which already serves recovery). This happens on a helper
  thread, not the shard. Live flushes queue in memory meanwhile, and the
  link switches to live once the gap is sent. While catching up, sync mode
  holds completions; a timeout policy turns that into a degraded async
  state rather than a stall (see below).
- **Retention.** A checkpoint on the primary deletes WAL segments the
  checkpoint covers. With a standby attached, it also keeps any segment
  holding LSNs the standby has not acked, so catch-up can always read from
  disk. A standby that has been away so long that its gap is gone has to
  be reseeded.
- **Seeding.** v1 seeds a standby by copying a stopped primary's data
  directory, or by starting both on a new space. Shipping a checkpoint
  over the link is the follow-up that removes the copy step.

## Failure handling

- **Standby lost.** In sync mode the primary stops completing durable
  writes and reports why. After `replica_timeout_ms` (configurable,
  default 2 s) it continues in async mode, keeps WAL for catch-up, and
  says so in its stats and log. A deployment that prefers to stall forever
  sets the timeout to 0. Either way the choice is explicit, not silent. A
  standby that hangs with its socket open (stopped, or wedged) counts as
  lost once it acks nothing new for the same timeout while records wait,
  or leaves the primary's dial or Hello unanswered that long; the primary
  then dials again.
  With witnesses (below) the primary never continues alone: past the
  timeout it records NOT READY, keeps serving reads, and writes wait for
  the standby.
- **Primary lost.** An operator (or, later, an arbiter) promotes the
  standby: in place with `Engine::promote(term)` (`snc_server`: SIGUSR1), or by
  stopping it and starting it as a primary on its data directory. Every
  write acknowledged in sync mode is in its WAL. Follow-ups in flight
  (transfers' credits and settles) resume from the objects' resume hooks,
  as after any crash (docs/TRANSFERS.md). `snc_witness` can decide when
  (below).
- **Fencing by term.** Each superblock carries a term; promotion bumps it,
  the handshake carries it, and a standby refuses a primary of an older
  term. A standby takes on a newer primary's term, on disk, before it
  answers (AFR-R-60, docs/AFR_STANDBY_TERM.md), so a failed node that
  returns with plain `--standby` can be promoted again. An old primary that comes back therefore cannot get its writes
  acknowledged by any standby of the new primary. With sync replication
  and `replica_timeout_ms = 0` it then acknowledges no durable write at
  all; with a nonzero timeout and no witness it would degrade and carry on
  alone, so such a deployment sets the timeout to 0, keeps a replaced
  primary down, or runs a witness. Reads wait for durability by default and stall the same way; a read
  that skips that wait can still be served by such a primary.
- **Stray connections (AFR-R-42).** A new connection to a standby's
  replication port replaces its link only once its Hello passes every
  handshake check, so a primary that reconnects after its old link died
  takes over, and a port scan or a TCP health check does not drop the live
  link. A refused Hello is answered and closed; the link stays. Connections
  still owing a whole Hello are kept at most 4 at a time and for at most
  1 s each (`Receiver::kMaxPending`, `kHelloNs`); when full, the oldest one
  from the address holding the most is closed, so silent connections from
  one host cannot push out a primary connecting from another. Not covered:
  a flood from the primary's own address or from many addresses can still
  delay a reconnect whose Hello is slow to arrive; a forged Hello still
  takes over (AFR-R-21: the port is unauthenticated).
- **What a standby keeps in memory (AFR-R-15).** It takes the stream one
  atomic group at a time, so a frame may be larger than its memory. A record
  with more than 1 MiB of payload, or a group of more than 4 records, ends
  the link. While its log has `--wal-buffer-budget-bytes` or more waiting for
  the disk, it takes no more: its receive buffer (5 MiB) fills, and TCP slows
  the primary. A shard thus holds at most the budget, one group above it and
  that buffer. Of its answers one waits for a primary that does not read; the
  later ones become the next. If its disk stands still for longer than the lease, the
  primary's questions wait unread, and a primary with witnesses answers reads
  `E_STALE` until NOT READY is on record.

### What STATUS says about copies

Four fields end the admin `STATUS` line, on every node:

| Field | Value |
|---|---|
| `min_copies` | Durable copies this node's flags ask for under an OK: 2 with `--witness`, or with synchronous `--replica-of` at `--replica-timeout-ms 0`; 1 otherwise; 0 without `--data-dir` |
| `achievable` | What a durable write gets now. `ha`: an OK once two copies hold it. `local`: an OK from this copy alone. `wait`: no OK now (the standby is away, unproven or catching up, the primary has no authority, or the node is not a primary). `none`: no `--data-dir` |
| `writes_waiting` | Answers held for durability now, including reads of an object with a waiting write |
| `reduced` | 1 when `min_copies` is 2 and the other copy is not known to hold every acknowledged write |

With `--witness`, `achievable` is never `local`. A standby that hangs with its socket
open reads `ha` until the timeout drops it.

## Automatic failover

`snc_witness` is a third process that decides two things, and records
each decision (written and synced) before anyone acts on it:

- **Whether the standby may be promoted: READY or NOT READY.** A sync
  primary started with `--witness` that passes its timeout tells the
  witnesses `NOTREADY` (answered `OK v=N`; `DEGRADE` is the older form),
  accepted only from the term they consider current. From then on they do
  not promote its standby, so the primary may answer reads without the
  standby's lease. **It still acknowledges no DURABLE write until two copies
  hold it** (TC-2, [AFR_TWO_COPY_DEFAULT.md](AFR_TWO_COPY_DEFAULT.md)): a write
  sent meanwhile is logged here and answered once the standby is back and
  has it. Until then its outcome is unknown to the client, which may retry
  it only with its original session and sequence. A node that starts
  serving alone, after `--resume-single-copy` or a promotion, cannot tell
  which recovered writes the other node holds: it answers a resend of any
  of them only once a standby holds its whole log. It does serve reads of
  them, so a read there may show a write never answered OK, and proves no
  second copy. When the standby is back in sync the primary says so
  (`READY ... after=N`, naming the NOT READY its proof follows;
  [SYNC_READINESS.md](SYNC_READINESS.md) section 7); older primaries'
  `SYNCED` is refused.
- **When to promote the standby.** It polls both nodes' admin ports
  (`snc_server --admin-port`) with `HEALTH`, which the node answers
  without waiting on its shard threads, so a long task on a shard does
  not read as death ([HEALTH_DECOUPLING.md](HEALTH_DECOUPLING.md); a node
  without `HEALTH` is polled with `STATUS`). If the primary has not
  answered for `--failover-ms` (a witness that itself stood still in that
  time asks it once more first, AFR-R-73), and the standby answers `STATUS`
  (every shard of it, within `--poll-ms`) as a standby in the same space and
  term, and the state on record is READY, it records the new term and
  promotes the standby (`PROMOTE`). Otherwise it does not: the standby
  may lack acknowledged writes, so it waits for the primary. READY means
  the primary of the current term has said `READY` after proving its
  standby holds every acknowledged write; a primary first learned, a
  promotion, a standby past the timeout, a reseed and a primary restart all
  record NOT READY ([SYNC_READINESS.md](SYNC_READINESS.md), blocker B2). An
  answer to `HEALTH` proves the process is alive, nothing more: a primary
  whose shard is stuck but whose process answers is not failed over.

Together these keep one rule: **a write is acknowledged only if the node
that will serve next has it**, and under witnesses only once two copies do.
A primary that is cut off rather than dead (from the witness, or from
everything) is fenced twice: its standby, once promoted, refuses its
term; and the witness refuses its NOT READY. It acknowledges
nothing durable, and with the primary lease (below) it answers nothing.

**A fenced primary withdraws.** A promoted node keeps its replication
listeners, which from then on refuse every primary, with "term replaced"
for an older one. An old primary still running that reconnects there (or
that a witness answers `NO term ... was replaced`) knows it is fenced for
good and leaves the data plane: it closes its node links (docs/CLUSTER.md),
runs no more follow-ups, answers new ops `E_STANDBY`, and answers ops that
were waiting for its standby's ack `E_FENCED`: in doubt, since the promoted
standby may hold them (a session client's resend is safe, and
`net::Client` fails over on either). Its admin port stays up and reports
`role=f`; only a restart (e.g. `--rejoin`) brings it back, as a standby.

The witnesses also hold the cluster's placement map (docs/CLUSTER.md,
"Starting from the control plane"): a second state machine (`placement`)
on the same Paxos library (`tools/paxos.h`), next to the pair's (`ha/0`).
Each machine has its own versions; neither ever changes the other. A
witness started without `--primary`/`--standby` serves placement only.
State files from before the split are read as `ha/0`.

One quorum can serve every group of a cluster: `--group G=PRIMARY:ADMIN,
STANDBY:ADMIN` (repeated) watches each group's pair on its own machine,
`ha/G`, with its own terms and grants; `--primary`/`--standby` are group 0.
A clustered primary names its group in `NOTREADY` and `READY`. The quorum
also hands out cluster-wide mint lease blocks (`leases`,
docs/CONTROL_PLANE.md section 11).

### Replicated witnesses

One witness is a single point of failure for availability: while it is
down, failover waits, and so do the reads of a primary past its timeout. Started with
`--id I --peers H:P,H:P,H:P` (every witness, this one at index I), N
witnesses (3 or 5) keep one decision state between them, and any minority
of them may be down.

- **One state, changed by Paxos.** The state (space, term, readiness, failed
  over) has a version. Every change (learning the primary, a NOT READY, the
  standby back in sync, a promotion) is the value of one single-decree
  Paxos instance, the one for the next version: a majority of witnesses
  promises a ballot, then accepts the value. A proposer that finds a value
  already accepted in that instance proposes that value instead, then
  retries its own change on the newer state. Promises and accepts are
  synced to each witness's state file before they are answered.
- **NOT READY and a promotion exclude each other.** Each is a change to the
  same version of the state, checked against it (a promotion needs READY;
  a NOT READY needs the term not replaced). Only one value is chosen
  per version, so a NOT READY can never be accepted while the standby is
  promoted over that primary, whichever witnesses each request reached.
- **Any witness serves.** The primary sends `NOTREADY` and `READY` to the
  first witness on its `--witness` list that answers (one that does not
  know them, an older binary, is skipped); that witness runs the
  Paxos round and answers `OK` only once the change is chosen. Every
  witness watches the nodes and may propose the promotion; whichever
  witnesses learn it promote the standby (`PROMOTE` is idempotent).
- **A lost answer is safe.** A NOT READY chosen without the primary hearing
  `OK` only makes the witnesses more careful (they will not promote); the
  primary asks again and gets `OK` for the one already chosen. The primary
  stops relying on NOT READY before telling the witnesses
  its standby is back, and keeps telling them until one confirms.

### Failing over again

The witnesses watch two nodes, not two roles: `--primary` and `--standby`
name them as they start, and the decision state records which node holds
the current term. After a failover:

1. The promoted node records NOT READY for its new term and serves reads.
   Its writes wait for the other node to rejoin, however long that takes,
   so restart it at once. Every node of the group, the standby included,
   therefore starts with `--witness` and `--replica-of` the other node (a
   standby ignores both until it is promoted); `--witness` without
   `--replica-of` is refused (exit 2).
2. The old primary is restarted as its standby, seeded from it. With
   `--rejoin STANDBY_PORT,PEER:ADMIN,PEER:SEED` this happens on its own
   when the node is restarted with its usual command line: before serving,
   it asks the other node, finds it primary of the same space, moves its
   own data directory aside (`DIR.stale-TIME`, kept for inspection, never
   deleted) and starts as that node's standby, seeded from it. A directory
   in which another server runs, or that was made while it asked, is not
   moved: the start is refused. The seed
   carries the new term, so the new primary's records are accepted. The
   number of the node's links goes on from the highest one in the
   directories moved aside (AFR-R-72). Keep those directories: where the
   highest number is missing or cannot be read, the other groups may refuse
   the node's links ("below the highest seen") until it is restarted with
   `--links-generation-min G`, G above the highest they report
   (`GAUGES xnode_highest_incarnation`).
3. Once that standby is back in sync (its link has proven it holds every
   durable record), the primary answers the waiting writes and reports
   `READY`, and the witnesses will promote the old primary if the new one fails.
   Until then a second failure makes the group unavailable, not wrong.

No witness is restarted and no configuration changes. A supervisor that
restarts a failed process (systemd's `Restart=always`, for example) is all
that is needed for the pair to heal after a failover. The pair's first
start is a separate step: the node that will run with `--rejoin` starts
first without it and generates the space; the other node then starts as its
standby with `--space-uuid` set to the UUID it printed. From then on
`--rejoin` compares against the UUID in its own data directory. Keep
`--space-uuid` with that UUID on the supervised command line all the same:
on an empty directory (a replaced disk, or a rejoin that died after moving
the directory aside) `--rejoin` needs it, and starts only as the standby
of a primary of that space; with the peer unreachable, a standby, or
another space's primary it is refused (N1), so a primary's disk is
recreated from its peer only while the peer serves. (With `--control` the
space is the map's instead.)

Limits of this version:

- **Two nodes.** The witnesses watch one pair; a third node (a second
  standby) is not supported.
- **Rejoin covers the node started as primary.** A node started with
  `--standby` that was promoted and then failed comes back as a standby
  with its old data; if that data diverged (writes it logged that never
  reached the other copy),
  the new primary refuses it and it has to be reseeded by hand.
- **Each rejoin keeps a full copy aside.** Old `.stale-` directories are
  left for an operator to remove.
- **A majority of witnesses must be up** for failover or for a primary
  past its timeout to serve reads: availability needs them, safety does
  not. With three, one may be down. A single witness (no `--peers`) runs
  the same protocol with itself as the majority. Their state files survive
  restarts.
- **A majority of witnesses must also save within 300 ms.** A witness saves
  its state file (two fsyncs) before it answers a round, and a round waits
  300 ms. While a majority's saves take longer, every decision ends in
  `NO no quorum`: no NOT READY, no READY, no lease block and **no
  failover**. Nothing wrong is decided, and the pending promotion goes
  through once the disk is fast again. With three witnesses and one down,
  one slow disk among the other two is enough. So keep a witness's
  `--state` off a disk that stalls, such as the data disk under a
  checkpoint. Measured with delayed fsyncs: `PAXOS_BALLOTS.md`, section 8.
- **Membership is fixed** by the command line; changing it needs all
  witnesses restarted with the new list and the same state.
- **Failure detection is the witness's view.** A primary the witness
  cannot reach but clients can is promoted over; the fencing above makes
  that safe for durable writes, at the cost of those clients' availability
  until they move to the new primary. A `net::Client` with endpoints and
  a session moves itself and resends safely (docs/RETRIES.md).
- Reads that skip the durability wait can still be served by a fenced
  primary.
- **A term is believed, not checked** (AFR-R-60). A standby takes on the
  term of any primary that names its space, slot map, history and lease
  authority, however high it is. Two primaries that already are at one
  term are not repaired. Without witnesses, do not start a standby's
  directory as a primary while its partner may still serve: at the same
  term neither fences the other.

## Primary lease (AFR-R-09)

A sync primary with witnesses (`--witness`, `replica_degrade_gated`)
admits a client request only while it holds authority; otherwise a new request
(read, write, create, delete, index lookup) answers `E_STALE`, follow-ups
are held, and `net::Client` fails over as for `E_STANDBY`
([AFR_PRIMARY_LEASE_DESIGN.md](AFR_PRIMARY_LEASE_DESIGN.md), #620).

- **Authority** is either the lease or NOT READY on record: the
  witnesses answered OK to this node's NOTREADY/DEGRADE at its current
  term. `snc_server` clears the second before it asks READY, and a shard
  counts as ready only while it holds its lease. Neither counts until the
  witnesses have recorded this node primary at its term (ED-7, "New group").
- **The lease.** Each shard's primary sends a ping (stamped with its own
  `CLOCK_BOOTTIME`) every L/4, ahead of disk catch-up; the standby grants
  until its own clock + L when it processes the ping and answers at once.
  The primary's lease ends at `ping_ts + 0.9 L`. L = 1 s, a constant. An
  unanswered ping counts as owed, so a silent standby times out an idle
  link.
- **Promotion** waits until every grant the standby gave has ended, so
  the old primary's lease is over before the new one serves.
- **Start.** Grants are not kept across a restart, so every grant a
  replicated node might have given is taken to last until start + L: a
  primary waits that out before its standby link starts, and a standby
  promoted within it waits too.
- **Clock contract** (AFR-G-46): clocks may run at most 5% fast or slow
  and must keep counting through suspend. A VM pause that hides time,
  or drift beyond 5%, is outside it.
- **`--replica-timeout-ms 0` with `--witness` is not needed** and costs
  reads: NOT READY is never asked, so once the standby is gone and the lease
  has ended reads answer `E_STALE`, and a hung link is never dropped.
- **Refused at start (PL-6):** `--async-replica` with `--witness` (the
  witnesses would promote a standby that lacks acknowledged writes,
  AFR-R-10), `--witness` without `--replica-of` (a promoted node without it
  has no second copy to wait for, TC-4), `--replica-of` without `--data-dir` or
  without a host (it served without its standby, and said nothing), and `--replica-of` without `--witness` (async, or sync
  running alone after `--replica-timeout-ms` other than 0, AFR-R-11) unless
  `--accept-acked-write-loss` accepts that a failover can lose
  acknowledged writes. Only `snc_server` checks this: Engine API callers
  set `replica_sync` and `replica_degrade_gated` themselves.
- **Not covered:** without `--witness`, an unguarded admin `PROMOTE`
  (AFR-R-13; under witnesses it is guarded, see "Restart yield and
  promotion proof" below). And witnesses
  that recorded READY for a pair in an earlier run with `--witness` still
  promote its standby after the pair restarts without `--witness` (with
  `--accept-acked-write-loss`); what the primary acknowledged while its
  standby was behind is lost (FACT-RUN, async and sync, #671). Before such
  a restart, restart every witness without any watch for this pair (its
  `--primary`/`--standby`, which is group 0, and any `--group G=...`
  naming it), keeping unrelated groups and the same state files, and
  finish that before the pair starts without `--witness`: they then
  promote nothing (FACT-RUN). The old READY stays in that state file, so
  to bring a standalone pair back under the witnesses, name it with a
  group number they never used (`--group G=...`, the same G on every
  witness), and never use the old number, or any number retired this way,
  for that space again: a fresh group starts NOT READY (FACT-RUN: no
  promotion while ungated; READY and failover once back with `--witness`;
  leaving again after READY on the new group, with every watch removed,
  promotes nothing, while removing only `--primary`/`--standby` leaves the
  new group's watch and loses writes). Clustered nodes send their
  configured group, so do not renumber them this way. Owner decision
  SR-1..SR-5 (docs/handoff/SR_Stale_Ready_Owner_Decision.md): no code fix
  for now (docs/AFR_STALE_READY_DESIGN.md).

**The two-copy rule in an upgrade** (TC-2, TC-4): it holds only while the
primary runs a build that has it; in a mixed pair an older primary still
answers alone past its timeout. A command line with `--witness` and no
`--replica-of` must be fixed first: the new build refuses it. A group with
one member in the placement map runs with `--control` and no `--witness`.

**Upgrading a pair is a cutover, not a rolling restart.** The wire is
SNCREPL6 (since the standby proof, docs/AFR_RESTART_YIELD_BUILD_PLAN.md S1; SNCREPL5 before); it and
the previous version refuse each other, and a refused handshake does
not put the witnesses into NOT READY, so a mixed pair could leave an
ungated old primary serving while the new standby is promoted. So:

1. Disable whatever restarts the nodes for both, stop the standby, then
   the primary, and only then replace the binaries. The standby goes
   first so the primary asks DEGRADE and no old-build node can be
   promoted. A fenced old primary must be stopped too: its fence is in
   memory.
2. Start both on the new build in the usual order.
3. If the witnesses promoted the standby in between (it came up first
   while the primary was gone past `failover_ms`), that is a normal
   failover between new-build nodes: bring the other directory back as
   its standby (`--rejoin`) and follow the witnesses' term and roles.

**The standby-term fix (AFR-R-60)** changes neither the wire nor a file,
so from a build that already speaks SNCREPL6 it needs no cutover. Upgrade
the witnesses first, one at a time, then the nodes in either order. A node
still on the old build that returns with plain `--standby` stays
unpromotable until it is upgraded.

## Restart yield and promotion proof (AFR-R-56)

A sync pair with witnesses no longer loses an acknowledged write when one
node loses its newest flush and restarts: a restarted standby is not
promoted without proof, and a restarted primary checks its standby before
it serves (S1-S3: #689, #692, #696; design
[AFR_RESTART_YIELD_DESIGN.md](AFR_RESTART_YIELD_DESIGN.md), plan
[AFR_RESTART_YIELD_BUILD_PLAN.md](AFR_RESTART_YIELD_BUILD_PLAN.md), owner
decisions in `docs/handoff/AFR_R56_Owner_Decision.md` and
`AFR_R56_Build_Go.md`). Without `--witness` nothing here applies.

- **Proof (R1).** While a shard's sync readiness holds, its primary sends
  a `proven` frame (SNCREPL6). The standby keeps it in memory only: lost at
  process start, kept across link loss. STATUS says `proven=1` when every
  shard holds one at the standby's term.
- **Promotion guard.** The witnesses propose only a standby that reports
  `proven=1`, and send `PROMOTE <term> <uuid>` on every attempt. The node
  checks term + 1, its space and the proof where the promotion executes,
  then reads the record (`SLOT`, a linear read that also names the asker's
  slot by its endpoint) and needs it to name this node at that term.
  SIGUSR1 alone and bare `PROMOTE` promote nothing. `--admin-endpoint`
  says how the witnesses dial a node behind a proxy or NAT.
- **`--rejoin` (rule RJ).** The record decides: no witness majority, exit
  5; the record names the other node and it is not primary, exit 6; the
  record names this node at a term this directory never reached, exit 7
  (see the exit table).
- **Restart yield (Y1).** A primary restarting with a standby, inside
  `Engine::start` after recovery and before new WAL segments, links,
  follow-ups or any port, probes each shard's standby (a replication
  Hello) and compares positions and tail CRCs. Before that a start has
  taken a lease block and committed its superblock (term unchanged); a
  refused start keeps those two writes; a conflict also leaves `ha-hold`
  (see below).
- **NOT READY fence.** `DEGRADE` and `NOTREADY` carry `after=N`, the last
  version the node was answered; a witness refuses one older than a READY
  (`NO ready since v=M`).

**Start-up exit statuses** (`snc_server` under `--witness`):

| Exit | Meaning | What the operator does |
|---|---|---|
| 1 | The superblock could not be read, one appeared after the first read found none, or the `ha-hold` write failed | Fix the disk or directory, then start again |
| 2 | `--witness` without `--replica-of`, or `--resume-single-copy` refused: not a whole decimal term, no record naming this node primary at that term (a fresh group has none), the other node is primary, or used where it does not apply | Name the other node, use the record's term, or start the standby |
| 5 | No witness majority answered, or the witnesses do not dial this node's endpoint (with `--control`, also at a group's first start) | Bring witnesses back; check `--admin-endpoint` |
| 6 | The record names the other node, or another term (an empty directory named at any term exits 12) | Start this node with `--rejoin` (standby) |
| 7 | `--rejoin`: the record names this node at a term this directory never reached | Step 5 |
| 8 | `DIR/ha-hold` exists | See "Conflict hold" |
| 9 | A standby shard is ahead: yield to it | Find out whether the witnesses promoted the standby (step 0). If they did and it serves, `--rejoin` this node. If not (the standby is unproven, stopped, or the group degraded), step 4 |
| 10 | Conflict with the standby: `ha-hold` is written durably, which is certain. NOT READY is then asked of the witnesses in turn until one answers; after a timeout the decision is unknown (it may have been chosen with its reply lost), and under a fresh group nothing is asked. The standby may have been promoted | Step 3 |
| 11 | A standby shard did not answer: never serves on a timeout | Start or repair the standby; see "Standby gone" |
| 12 | The record names this node, but its directory has no superblock (AFR-R-59) | See "Emptied primary" |

After its command line (2), a node checks in this order: 8, then 5, then 12, then 2, 6 or 7, and only then the standby (9, 10, 11). Under
`--rejoin`, a directory with no superblock that is named primary at any term exits 12, never 7: FORCE is not for it.

**Emptied primary (exit 12).** The group already had a primary and this node has no data: its disk was lost, replaced or
not mounted. The standby may hold the only copy. **Never clear or reseed a standby because a primary that is
unexpectedly empty asks for it.** Stop the service first, so that a supervisor does not restart it in a loop. Then:

- the disk is only unmounted: mount it and start the node as usual;
- the witnesses promoted the standby (step 0): start this node with `--rejoin`;
- nobody was promoted: step 4, if its conditions hold.

**New group.** With witnesses, a new group's primary runs no client operation (`E_STALE`) and takes no slot until
a majority of the witnesses has recorded it as primary (AFR-R-59, ED-7). That takes one poll. If it lasts, the log says
`this primary is not on record yet` with the reason, and `STATUS` says `achievable=wait`: check that a majority of the
witnesses runs and can reach the primary at its `--admin-endpoint`.

A group started with `--control` but without `--witness` has no such check (AFR-R-59, open): there an emptied primary
starts and serves an empty database. Make the service require its data mount.

**Runbook.** `--resume-single-copy` and `PROMOTE FORCE` are explicit
operator exceptions that accept possible loss of acknowledged writes;
everything else above is automatic. In every step below the serving node
answers reads, and its writes wait until the other copy is seeded and back
in sync: a step is finished only when `STATUS` says `achievable=ha`.

0. **Before any destructive step**, in this order:
   - disable automatic restarts of both nodes;
   - record each node's role while it still answers (admin `HEALTH`);
   - stop both nodes and wait for each process to exit
     ([BACKUP_RESTORE.md](BACKUP_RESTORE.md), "Backup" step 2);
   - copy both data directories aside, whole, and keep the copies until
     the group is READY again;
   - read the witnesses' current decision linearly (`SLOT <uuid> <admin
     endpoint> [group]` on a witness), and read it again just before any
     step that clears or replaces a directory.

   If the record names the standby at a newer term than its directory
   (a promotion decided, serving or not), go to step 5 and clear nothing.
   If the decision cannot be established (no majority answers), keep both
   directories and stop.
1. **Standby down, primary restarting (exit 11).** Start the standby, or
   find why it does not answer; the supervisor's retry then serves. Only
   if the standby is gone for good: start the primary once with
   `--resume-single-copy <term>`, where `<term>` is the term the record
   names this node primary at (this directory's term). It is refused under
   a fresh group and on `ha-hold` (exit 8). A shard that answers ahead
   still yields (exit 9), and one that answers in conflict still writes
   `ha-hold` (exit 10), override or not. It logs possible loss of
   acknowledged writes (G-35). It then serves reads only; writes wait. Clear the standby's directory and seed
   it (`--seed-from`). Do not start a blank replacement standby instead:
   it answers as behind even if the missing standby held the only copy of
   an acknowledged flush, which skips that explicit acceptance.
2. **Growing one node into a pair under witnesses** (initial growth only:
   the node never had a standby). Start the standby first (`--standby`
   with `--space-uuid`, `--witness` and `--replica-of`), then the primary. No override is needed or
   accepted under a fresh group.
3. **Conflict hold (exit 10, then 8).** `ha-hold` names the reason. Only
   "differs from the standby's" is proven divergence (both copies hold the
   record, with different CRCs). "standby refused this primary", "unknown
   crc" and "is not here to compare" say only that the copies could not be
   matched; none alone establishes which copy to discard. The primary's
   node never serves while `ha-hold` exists; the standby may have been
   promoted meanwhile. Do step 0 first: a decided promotion goes to step 5,
   and a promoted standby that serves is a failover (clear the held node's
   directory and seed it as the standby). Otherwise, with the record still
   naming the primary at its directory's term, keep one copy:
   - keep the primary's: clearing the standby is the operator's decision
     to discard its copy, on independent evidence that the primary's copy
     covers every acknowledged write on every shard. In this order: stop
     the standby, remove `DIR/ha-hold`, start the primary with
     `--resume-single-copy <term>` (the record's term) and wait until it
     serves, then clear the standby and start it with `--seed-from`. Do not
     start an empty standby first: after a shard-count change it is refused
     and the primary holds again (`t7d`), and on a build without the
     AFR-R-60 fix, above term 0, the pair says READY but the standby is
     never promoted;
   - keep the standby's: step 4, if its conditions hold.

   Removing `ha-hold` without changing a copy only repeats the conflict
   (`tests/test_restart_yield.py` y17). The keep-the-primary path was run
   at term 1 (`experiments/afr_standby_term/hold.py`, 3 of 3 with and
   without the fix): READY, then a failover to the seeded standby with
   every balance right. Which copy holds the acknowledged writes is the
   operator's judgement: SNC only knows that it could not match them.
4. **Restore from the standby's copy** (standby ahead, nobody promoted:
   the standby was restarted and is unproven, or it was stopped; a
   degraded record is out of contract, below). FORCE does not help: it needs a record that already
   names the standby at its term + 1. Prerequisite, from step 0's linear
   read: it names the original primary at exactly the term of the
   standby's directory, and it is not degraded. A standby takes on its
   primary's term when the link forms, before it has caught up, so its
   directory's term does not say how far its copy got. That is necessary, not
   sufficient: the record shows current state, not its history at that
   term, and a standby that restarted can have lost its newest flush while
   the record stayed READY. So the operator also needs independent
   evidence that the standby's copy covers every acknowledged write on
   every shard (for example, client-side records of what was
   acknowledged). If a behind shard or a conflicting history leaves that
   unresolved, keep both directories and stop; that case is out of
   contract. After step 0, on the primary's
   node replace the whole data directory with a copy of the standby's,
   delete its `history` file (a new history, as in
   [AFR_BACKUP_RESTORE.md](AFR_BACKUP_RESTORE.md)) and, with `--control`,
   its `node` file (it names the standby, and the start would refuse
   it). Delete them only in the copy. Start the node with its usual
   primary arguments and `--resume-single-copy <term>` (the record's
   term), and verify that it serves the acknowledged writes. Only then
   clear the standby's directory and seed it (`--seed-from`); the copy
   from step 0 stays until READY.
   FACT-RUN 3 of 3: `experiments/afr_restart_yield/restore_b.py`
   (one account, the standby ahead by one acknowledged deposit, the record
   READY at term 0 naming the primary; every acknowledged write kept, READY
   again, failover after), and with `--control` for a primary that lost
   its disk (`tests/test_empty_primary.py` both). A restore across shards where the copies differ
   in direction is not run.
5. **A decided promotion not executed** (after a cutover the standby is
   unproven in its new process; exit 7 on `--rejoin`). The record names
   the standby B at `T+1`. Start B with `--standby` and send its admin
   `PROMOTE FORCE <T+1>`; it is accepted only on the node the record names,
   only when `T+1` is exactly B's directory term + 1, and it logs possible
   loss of acknowledged writes. B then serves reads; seed the other node
   from it so writes go on. If the terms differ by more than one,
   there is no supported path: keep both directories. Step 4 does not
   apply here (the record names B at a newer term, so neither node can
   resume).
6. **A restored backup** (AFR_BACKUP_RESTORE.md, H1) starts with
   `--resume-single-copy <term>`, since its standby is cleared. A backup
   from before a failover exits 6 (H2).

**Not covered.**
- A standby that loses a write of its newest flush without restarting
  (FM-3) stays proven and can be promoted (INF; R2′ P5).
- Restarts where every shard is behind or equal resume the old term (the
  recorded R6.0 nonconformance).
- Two faults (both copies lose their newest flush) stay outside.
- Not run: a lost reply to the hold's NOT READY, and a promotion decided
  concurrently with the restart (plan T17 variants); `--resume-single-copy`
  and FORCE outside the cases tested in `tests/test_restart_yield.py` and
  `tests/test_promote_guard.py`.
- Engine API callers that set `restart_check` themselves are on their own:
  only `snc_server` makes the decision.

## Reads on the standby

A standby started with `standby_read_lease_ms` (`snc_server
--standby-reads MS`) serves READ ops; writes, creates, deletes and index
lookups stay refused (`E_STANDBY`). It serves them only under a **read
lease** from a sync primary, and answers `E_STALE` without one.

- Each shard's standby asks for a lease with its acks, at least four times
  per lease, stamping the request with its own clock. A primary that holds
  client acks for this standby (sync, not degraded) grants it: it echoes
  the stamp, and it will not continue without the standby until a lease
  length after it received the request. It grants none on a new link until
  the standby has shown on that link everything logged before it: those
  writes may have been answered without this standby, or with one that has
  lost them since. The standby counts from its stamp
  (earlier than the primary's receipt) and keeps a 10% margin for the two
  clocks' rates. Clocks need not agree, only run at about the same rate.
- **The guarantee:** a read on the standby sees every write the primary
  acknowledged before the read began. In sync mode the primary acks a
  write only after the standby has it durably; the lease keeps the primary
  from degrading (acking writes the standby lacks) while the standby may
  still be serving reads.
- **The cost:** a sync primary that loses a leasing standby waits for the
  later of its `replica_timeout_ms` and the lease before continuing alone.
  An async primary grants no leases, so its standby serves no reads.
- Leases are per shard, so a standby shard whose link is down refuses
  reads while its other shards serve.

## What v1 will deliver

1. Engine config: `replica_listen` (standby) and `replica_of`
   (primary), `replica_sync` (default true), `replica_timeout_ms`.
2. `snc_server --replica-of host:port` and `--standby --listen-port P`.
3. Tests:
   - Records on the standby match the primary's byte for byte.
   - A sync-acknowledged write survives SIGKILL of the primary followed by
     promotion of the standby, under transfers. Money is conserved and
     every acknowledged deposit is present.
   - The standby catches up after a disconnect.
   - Retention keeps unacked segments through a checkpoint.
4. Benchmarks: durable throughput and p99 with sync replication, with
   async, and without a standby, over loopback. Then the same against
   Redis with a replica and PostgreSQL with synchronous streaming
   replication.

## As built (v1)

- **Code.** `src/core/replication.{h,cpp}` (Sender and Receiver, framing,
  non-blocking sockets polled from each shard's loop), the hooks in
  `Shard` (`on_wal_flush`, `apply_replicated`, `poll_replication`, the
  `durable()` rule) and `WalStream::append_raw` plus an `on_flush` hook.
  `Engine::Config` gains `replica_host/port/sync/timeout_ms/retain_bytes`,
  `standby`, `standby_host` and `init_uuid`; `snc_server` gains
  `--replica-of`, `--async-replica`, `--replica-timeout-ms`, `--standby`,
  `--standby-host` and `--space-uuid`, and prints the space UUID.
  Round 2 adds `src/core/seed.{h,cpp}`, `read_stream_range` in storage,
  `Engine::Config` `replica_retain_disk_bytes`, `seed_port` and
  `seed_from`, and `snc_server` `--seed-port`, `--seed-from`,
  `--replica-retain-mib`, `--checkpoint-s` and `--report-ms` (a line of
  replication state every N ms).
- **Catch-up: memory, then WAL files** (round 2). Each primary shard keeps
  the records it has flushed and the standby has not acked, up to
  `replica_retain_bytes` (1 GiB by default). On reconnect the standby's
  `next_lsn` picks the resume point, mid-flush if need be. Anything older
  than memory holds is read back from the primary's WAL segments by a
  helper thread (off the shard's core, at lower priority) and sent first;
  the link then continues from memory. Records dropped from memory while
  the standby is live are sent from disk the same way.
- **Retention.** A primary checkpoint keeps the WAL segments its standby
  may still need (from the standby's last acked LSN), up to
  `replica_retain_disk_bytes` per shard (16 GiB by default) beyond what the
  checkpoint itself keeps. Past that budget the oldest go, and a standby
  that needs them is reported `repl_lost`: it must be reseeded, and the
  primary restarted, as it dials no standby any more until then.
- **Seeding** (round 2). A primary started with `seed_port`
  (`snc_server --seed-port P`) serves its active checkpoint's files. A
  standby started on an empty directory with `seed_from`
  (`--seed-from host:P`) fetches them during recovery, syncs them, and only
  then writes a superblock naming that checkpoint. A crash mid-seed
  leaves data and no superblock, and the next start refuses ("has data but
  no superblock; clear it first"): the operator clears the directory. This
  is an open defect, not intended behaviour
  (`docs/AFR_001_DURABILITY_CONTRACT.md` section 3, row C1). It then recovers from
  the checkpoint like any engine and connects at the checkpoint's LSNs;
  the primary sends the rest from its WAL files and memory. While a seed
  is sent, its checkpoint is not deleted, and the WAL from its LSNs is kept
  until the standby that is linked is past them (or for an hour); how far an
  earlier one had come does not count. A new standby can also
  start empty with the primary's space UUID (`--space-uuid`, after the
  primary has generated it; a new primary never takes one, N1 in
  `docs/AFR_SPACE_LINEAGE.md`), or from a copy of a stopped primary's
  directory. The handshake refuses another space, shard count or slot
  map.
- **Divergence.** A primary that crashes after shipping records it had not
  made durable comes back without them and reuses their LSNs. Its standby
  then holds records the primary does not. At each handshake the standby
  sends the crc of its last record; the primary compares it with its own
  record at that LSN (from memory or disk) before acking or sending
  anything, and a standby that is ahead or different is reported
  `repl_lost` with the LSN where they part. It must be reseeded.
- **Stop** waits for a connected standby to ack everything, so a clean
  stop leaves the two logs equal.
- **Mint leases.** Every node mints only from lease blocks of the one lease
  authority it names (`--leases` or `--witness` or `--control`, and
  `--lease-authority`; docs/AFR_LEASE_BLOCKS_FIRST_START.md); a standby
  takes no block, and a promotion takes a fresh one first.
- **Promotion in place** (`Engine::promote(term)`, only at its term + 1): each shard stops taking
  records and waits until every installed record is durable; the engine
  then takes leases above every ID the old primary minted, bumps the term
  and the generation in a durable superblock, resumes follow-ups, and
  starts shipping to `replica_host` if one is configured (`standby_port`
  keeps the port it listened on apart from the one it ships to). The
  secondary index is already current: a standby maintains it as it
  installs. Seeds carry the term, so a standby seeded from the new primary
  starts in its term.
- **Standby checkpoints** may truncate records it received, as on any
  engine; the two logs then agree where both have a record.
- **Tests** (`tests/test_replication.cpp`): equal logs and objects after a
  clean run; SIGKILL of a sync primary under transfers and deposits, then
  promotion, three rounds (every acked deposit present, transfers
  conserved, new IDs unique); a late standby catching up from memory, from
  WAL files after a checkpoint, and from a seed when the WAL it needs is
  gone; one without a seed reported lost; a standby killed while its
  primary writes and checkpoints catching up from WAL files on its return;
  a standby ahead of, or different from, a primary restored from an older
  copy refused; a sync primary with no standby degrading after its
  timeout; a standby promoted in place after its sync primary is SIGKILLed
  under transfers and deposits (every acked deposit kept, transfers
  conserved, term 1, new IDs unique, index keys changed on the primary
  found on the promoted node), then the old primary restarted with
  timeout 0: its deposit is not acknowledged and a standby seeded from the
  promoted node refuses it.

## Results

4-vCPU VM, one disk, loopback TCP, 1M accounts, every ack durable. The
standby writes its own WAL with fsync on the same disk.

**In process** (`bench/run_replication.sh`, `bench/results/replication.csv`;
`snc_bench`, 2 shards on cores 0-1, depth 256; the standby on cores 2-3;
3 runs, medians):

| Workload | No standby | Async standby | Sync standby |
| --- | --- | --- | --- |
| 50% reads | 1.49M ops/s, p99 1.0 ms | 0.93M, p99 1.8 ms | 0.81M, p99 2.1 ms |
| Deposits only | 557K, p99 1.6 ms | 484K, p99 2.0 ms | 327K, p99 2.6 ms |

**Against Redis and PostgreSQL** (`bench/conventional/run_replication.py`,
`bench/results/replication_stack.csv`; servers on cores 0-1, replica on
core 2, the same 50/50 workload as docs/CONVENTIONAL.md; SNC through
`snc_server` and one `net_bench` thread on core 3):

| System | No replica | Async replica | Sync replica |
| --- | --- | --- | --- |
| SNC | 1.06M ops/s | 868K (0.82×) | 640K (0.60×) |
| Redis, AOF always on both | 129K | 104K (0.80×) | not available |
| PostgreSQL, pipelined | 34K | 38K (1.10×) | 29K (0.84×) |

With a synchronous standby SNC does about 22× PostgreSQL with synchronous
streaming replication, and about 6× Redis with its (asynchronous)
replica.

What the numbers say:

1. **Sync costs 40-46% here, and most of it is not waiting.** Sync adds
   the standby's fsync and a loopback round trip to each group commit;
   p50 moves from 0.2 to 0.4 ms. But async, which waits for nothing,
   already costs 13-38%. On loopback the kernel charges TCP receive work
   to the sending core, the standby's shards take cores that the
   primary's io_uring workers used, and both WALs share one disk. A
   standby on its own machine with its own disk removes all three. This VM
   cannot show that, so these costs are an upper bound.
2. **The faster the primary, the more the standby costs in relative
   terms.** The 50/50 mix keeps 0.54× in process with sync, deposits-only
   keeps 0.59×: the fixed per-record costs above weigh more at 1.5M ops/s
   than at 557K.
3. **PostgreSQL's async replica is faster than none**: repeatable over 3
   runs, likely the restart that enabling `wal_level = replica` needs
   (fresh shared buffers and a checkpoint) rather than replication itself.
   Its sync cost (0.84× of none) is smaller in relative terms because
   each commit already waits on its own fsync with 8 connections; SNC's
   group commit is far shorter, so a round trip weighs more.
4. **Redis has no synchronous mode** for a script: `WAIT` cannot run
   inside `EVALSHA`. A Redis deposit acked with a replica can still be
   lost with the primary.
5. **A standby must not share cores with a spinning process.** A first
   run put the standby on the load generator's cores: sync throughput
   swung between 0.3K and 350K ops/s, with stalls of several seconds,
   because the standby's io_uring workers starved. The standby needs its
   cores (or a machine) to itself, like a primary.

### Seeding and catch-up

`bench/run_seeding.py`, `bench/results/seeding.csv`. Primary on cores 0-1
with a checkpoint every 4 s and 64 MiB of WAL in memory per shard; one
`net_bench` thread on core 3 (1M accounts, 50% reads, 12 s); a new
standby on core 2 seeding from the primary. 3 runs, medians.

| Case | Client ops/s | Standby caught up after | Seed | From WAL files |
| --- | --- | --- | --- | --- |
| No standby | 713K | | | |
| Standby joins 2 s into the run | 406K (0.57×) | 10.4 s | 0-244 MiB | 667 MiB |
| Standby joins after the run | | 4.8 s | 244 MiB | 246 MiB |

- **A new standby is caught up in about 5 s when the primary is idle**:
  the 244 MiB checkpoint of 1M accounts plus 250 MiB of WAL written
  since it, about 100 MiB/s over loopback on this disk.
- **Under load it takes about 10 s and costs the clients 43% over the
  run**: the standby has to catch up with WAL that keeps growing, the
  primary's shards send it all over loopback TCP (the kernel charges that
  to their cores), and the reader shares the one disk with both WALs.
  Where the run's latest checkpoint was still the initial empty one, the
  seed was empty and everything came from WAL files.

**Rate-limited catch-up** (`replica_catchup_bytes_per_s`, `snc_server
--catchup-mib-s`): a token bucket on what each shard sends from WAL files
(at most 10 ms of burst). `bench/results/seeding_rate.csv`, same setup,
5 runs alternating with a no-standby run; client throughput as a ratio
to the no-standby run next to it.

| Catch-up limit per shard | Client ops/s vs none (median, range) | Caught up after (median) |
| --- | --- | --- |
| none | 0.55× (0.47-0.81) | 11.9 s |
| 30 MiB/s | 0.63× (0.30-1.32) | 13.2 s |
| 15 MiB/s | 0.80× (0.36-1.16) | 23.7 s |

- **15 MiB/s per shard halves the clients' loss for twice the join
  time.** 30 MiB/s barely limits anything: unlimited catch-up already
  ran at about 30 MiB/s per shard here.
- **These runs are noisy.** The no-standby runs alone ranged from 317K to
  631K ops/s in this set, from the shared virtual disk, so the ratios
  carry wide ranges; the medians are the claim, and only roughly.
- The limit applies to WAL files only. Catch-up from memory is not
  limited: it is at most `replica_retain_bytes` and is what the standby
  needs next to go live.
- The limit must exceed the shard's WAL write rate, or the standby never
  catches up. A test checks the rate holds, catch-up completes, and the
  primary keeps its lease meanwhile (`test_late(SLOW)`).
- Under a limit, frames from disk are cut to what the rate sends in L/4
  (1 MiB at most), since a lease ping waits for the frame ahead of it.

### Promotion

`bench/run_promotion.py`, `bench/results/promotion.csv`. Primary on cores
0-1, sync replication (timeout 0) to a standby whose two shards share core
2; one `net_bench` thread on core 3 creates 1M accounts and runs 50% reads
for 5 s. Then the primary is SIGKILLed and the standby gets SIGUSR1.
3 runs.

| | Median | Range |
| --- | --- | --- |
| Client ops/s on the primary before | 632K | 621-660K |
| Promotion (signal to serving) | 0.052 s | 0.050-0.072 s |
| Client ops/s on the promoted node, no standby | 957K | 921K-1.01M |

- **Promotion takes about 50 ms for 1M accounts**, measured inside the
  engine and from outside (signal to the "promoted" line; the two agree
  within a millisecond). Most of it is the resume-hook pass over every
  object.
- **The standby keeps its index live** as it installs records (old key
  out, new key in, only when the key changes), so promotion does not
  rebuild it. Rebuilding took about 0.6 s here (0.55-0.64 s in the first
  version of this benchmark), 92% of the promotion. The primary's
  throughput with the live index, 632K, is within this VM's run-to-run
  spread of the 663K measured with it rebuilt at promotion.
- The promoted node runs without a standby until one is seeded from it;
  under witnesses its writes wait until then.

### Automatic failover

`bench/run_failover.py`, `bench/results/failover.csv`: primary on cores
0-1 (sync, 500 ms timeout, `--witness`), standby on core 2, witnesses with
`--failover-ms 500 --poll-ms 50`, one `net_bench` thread on core 3, 100K
accounts. Each case is checked, 3 runs of each case in each witness
configuration (one witness; three; three with one killed once the primary
is up, the one the primary lists first). All 36 passed. These numbers are
from before the two-copy rule: the cases below are as run then. Since TC-2
the script restarts the old primary (`--rejoin`) after each failover before
it expects a write to be acknowledged.

| Case | Checked |
| --- | --- |
| Primary SIGKILLed | the witnesses promote; the new primary serves |
| Standby stopped under load | the primary is granted and continues; resumed, it reports in sync; stopped again, a second grant; then the primary is killed and the witnesses do not promote the stale standby |
| Primary stopped (cut off) | the witnesses promote; the old primary, resumed, acknowledges no create from a new client and is refused; the new primary serves |
| Two failovers in a row | the primary is killed and the standby promoted; it runs alone under a grant and creates 20K accounts; the old primary is restarted with its original command line and rejoins (`--rejoin`: data moved aside, seeded from the new primary); once in sync, the new primary is killed and the old one promoted again; all 20K accounts are there |

Medians, in seconds:

| Witnesses | Kill to promoted | Decision and promotion | Client stall before a grant | Stop to promoted | Rejoin to in sync | Second failover |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | 0.51 | 0.016 | 0.54 | 0.55 | 0.71 | 0.51 |
| 3 | 0.49 | 0.015 | 0.53 | 0.54 | 0.97 | 0.52 |
| 3, one down | 0.48 | 0.017 | 0.54 | 0.54 | 0.76 | 0.54 |

- **Failover takes about half a second, almost all of it detection**
  (`--failover-ms`). Deciding by Paxos among three witnesses and promoting
  takes 15-30 ms. That includes each witness syncing its state file twice
  per decision.
- **The second failover is as fast as the first.** A failed primary
  rejoins as a standby and is back in sync in under a second (seeded from
  the new primary's checkpoint, then its WAL); from then on it can take
  over again, with no witness restarted.
- **With one of three witnesses down, nothing changes but a few
  milliseconds**: the primary's requests skip the dead witness (connection
  refused), and the other two are a majority.
- With two of three down there is no majority. The primary is not
  promoted over, and a primary past its timeout waits (checked by hand
  with `--down 2 --cases kill`: no failover).
- `tests/test_witness.py` (in ctest) races the two decisions against
  three witnesses with fake nodes. Each trial cuts the primary off from
  the witnesses' polling while it asks one witness, picked at random, to
  run alone. In 100 trials there were 68 grants and 32 promotions, and
  never both. Every live witness ended on the same state, including one
  trial with a witness down. Run as three independent witnesses (each its
  own majority), the same test finds a grant and a promotion together.
- Client throughput in these runs (130K-440K ops/s) varies with the
  shared disk; these runs measure correctness and timing, not throughput.

### Reads on the standby

`bench/run_standby_reads.py`, `bench/results/standby_reads.csv`: primary on
cores 0-1, sync replication to a standby with 200 ms leases whose two shards
share core 2; 1M accounts. A writer (deposits) and a reader (get_balance),
one `net_bench` thread each on core 3, 512 in flight, 8 s, 3 runs (medians).

| Reader on | Writer ops/s | Reader ops/s | Stale answers |
| --- | --- | --- | --- |
| Primary (2 cores) | 264K | 1.63M | |
| Standby (1 core) | 250K | 1.13M | 0 |

- **The standby serves 1.13M reads/s on one core** while applying the
  primary's 250K writes/s, with no stale answers: leases were renewed
  throughout.
- On this 4-vCPU VM the standby has half the primary's cores, so moving the
  reads there lowers the total. Where the standby has its own machine, its
  reads add to the primary's capacity instead of sharing it.
- Moving the reads off the primary barely changes the writer (264K vs
  250K, within run-to-run spread).
- `tests/test_replication.cpp` checks the guarantee: 3000 deposits, each
  read on the standby right after the primary acknowledged it, all seen;
  the primary stopped, reads turn `E_STALE` within 0.2 s; and a 100 ms
  timeout waits out a 1.5 s lease before the primary continues alone.

## Open questions for later rounds

- Fixed witness membership; one standby per primary; a promoted node
  whose data diverged is reseeded by hand.
- Index lookups on the standby (they gather across shards, each of which
  would need its lease).
- Standbys with a different shard count (records routed by slot rather
  than by stream).
- Choosing the catch-up limit automatically from the WAL write rate and
  the clients' load.
