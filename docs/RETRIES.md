# Safe client retries across a failover

Status: built (engine sessions, wire flag, failover-aware `net::Client`,
session expiry); see "As built". It follows automatic failover
(docs/REPLICATION.md), which promotes a standby but leaves clients pointed
at the dead primary, and leaves them unsure what happened to the requests
they had in flight.

## The problem

A client with requests in flight when its primary dies cannot tell which
of them were applied. Each was in one of three states:

1. never logged: lost with the primary;
2. logged on the standby but not acknowledged to the client;
3. acknowledged.

Resending all of them to the new primary repeats every request in state 2.
A deposit is applied twice. Reads are harmless to repeat; creates, deposits,
transfers and other mutations are not.

## Proposal: per-client sequences, remembered in the WAL

The approach is the one Kafka's idempotent producer uses, fitted to SNC's
shards.

- **Sessions.** A client that wants safe retries opens a session on each
  owner shard with an `OPEN` request; the shard answers with a SessionID,
  the ObjectID of a new session object, once it is durable (AFR-R-06,
  docs/AFR_SESSION_EXPIRY.md; before that the client chose a `client_id`).
  It gives its requests to that shard increasing sequence numbers
  (`ExecOptions::session`, `seq`), in the order it sends them on that
  shard's connection. `net::Client` numbers every request on a session,
  reads included, so the sequences of its mutations can have gaps (a
  mutation, a read and a mutation are 1, 2 and 3). The owner records only
  mutations: a read with a prefix is run again on a resend, never
  answered from the session. Deletes are not sequenced: a sequenced
  delete ignores its prefix (IDs are never reused, so a resent delete
  cannot remove anything new; it can answer `E_NOT_FOUND`).
- **The owner remembers the last sequence.** Each shard keeps a session
  per client: `{last_seq, last_status, last_version}` and a hash of that
  request. It is
  stored as a small system object of a `Session` type, found by its
  SessionID. Storing it this way means sessions get
  the same treatment as any object, with no new machinery: WAL, checkpoint,
  replication to the standby (with its live index), recovery and
  promotion.
- **Logged with the op.** A sequenced request updates its session in the
  same atomic WAL group as the object it changes, using the same-shard
  group transfers already use (`OpCtx::local`, `kRecGroupNext`). A standby
  therefore holds a write exactly when it holds the session's record of it.
  Requests that fail (`E_APP`, `E_VERSION_CONFLICT`, `E_NOT_FOUND`) change
  nothing and are not logged; a retry runs them again, which can apply at
  most once. Every sequence number up to `last_seq` was decided: applied,
  or failed with no effect.
- **Duplicates.** A request with `seq <= last_seq` is not run again, and
  gets its answer before any refusal a new request would get (`E_MOVED`,
  `E_MIGRATING`, `E_OVERLOADED`): a client may resend a refused request as a
  new one, so refusing a duplicate would apply it twice.
  - **Only a primary with authority refuses (AFR-R-61).** In a synchronous
    pair with witnesses, a node without a valid lease answers a sequenced
    request `E_STALE`, or `E_NOT_OWNER` from the wrong shard, whatever its
    load, sessions or map. The client then sends the same request, with the
    same sequence, to the other node. So a plain `E_OVERLOADED` never comes
    from a primary that was replaced.
  - **An earlier copy (AFR-R-62, docs/AFR_LATE_COPY.md):** a refusal is not
    recorded, so an earlier copy of the request, sent on a connection the
    client gave up, could arrive later and run. Each shard therefore runs a
    session's requests only from the newest connection that has used the
    session, and closes an older one that sends more.
  - **After `E_STALE`:** the primary may serve again a moment later. Were it
    to run a later request of the same connection then, the refused one, sent
    again, would be answered `E_REPLAYED_OLD` though it never ran. So once a
    sequenced request is refused with `E_STALE`, its connection counts as an
    older one for that session.
    - **With `net::Client`,** which also checks that every connection
      reaches a primary before it sends on it, `E_APP`, `E_NOT_FOUND`,
      `E_VERSION_CONFLICT`, `E_MIGRATING` and `E_OVERLOADED` mean: not
      applied, and never will be. Send it as a new request, or give up.
      Both the nodes and the client must have this change.
      `E_SESSION_EXPIRED` and `E_REPLAYED_OLD` stay in doubt. So does a
      refused delete that was sent twice: deletes are not sequenced.
    - **Any other client, or a node or client without the change:** the
      same holds only if every copy sent was refused. If an earlier copy was
      never answered, the request is in doubt: read the state before
      deciding, and do not send it as a new one blindly.
  - **Exception (S1.2, docs/S1_2_REPLAY.md):** waiting for the session
    record's durability takes the waiter budget like any other answer.
    With no room, the duplicate is answered `E_OVERLOADED` **with
    `replayed` set** (`kRespReplayed`). That pair means "applied; answer
    not ready". A client must resend the same request, with the same
    sequence, and never reissue it as a new one. `net::Client` does this
    itself every 2 ms and never hands the refusal to its caller
    (`replay_retries()`). If a later request lands first, the resend is
    answered `E_REPLAYED_OLD`; it is never applied twice.
  - **Same answer after a changed shard count:** a sync primary restarted
    with another `--shards` answers it for a session that moved to a shard
    that had logged nothing, until every shard has proven its standby
    (the seeded standby holds the state recovered here).
  Specifically:
  - When `seq == last_seq`, the owner answers with the recorded status and
    version, marked `replayed`. It waits for that record to be durable, as
    for any write.
  - When `seq == last_seq` but the request is another one, it answers
    `E_BAD_ARGS` without `replayed` and runs nothing (AFR-R-05). Another
    kind, op or type, target, expected version or arguments make another
    request; the durability flags do not. A session whose last change was
    logged by a build before this rule has no hash until its next change,
    and is answered as before.
  - When `seq < last_seq`, it answers `E_REPLAYED_OLD`: decided earlier
    (applied, or failed with no effect), with the outcome not kept.
  - When the shard does not hold the session (expired, or never opened
    on it), it answers `E_SESSION_EXPIRED` and runs nothing. Every
    unanswered request of that session is in doubt. `seq` 0 is refused
    `E_BAD_ARGS`.
  - A gap (`seq > last_seq + 1`) is normal: failed requests leave gaps, and
    so do requests lost unlogged in a failover. The owner runs the request.
- **Ordering.** A sequence is per (client, owner shard), so a client must
  route sequenced requests to the owner. The owner-aware client already
  does: forwarding through another shard could reorder them. A misrouted
  sequenced request is refused, not forwarded.

## Client side

`net::Client` takes a list of endpoints (primary, standby). When a
connection fails, or a node answers `E_STANDBY`:

1. It tries the other endpoint until one serves, following the witness's
   promotion.
2. It resends every unanswered sequenced request in its original order,
   with its original sequence number.
3. It resends unanswered reads as they are.

After each connect it first sends a `DELETE` without a target on every shard's
connection, and nothing more until each is answered. Only `E_NOT_FOUND`,
`E_MOVED`, `E_MIGRATING` and `E_OVERLOADED` make the node a primary; any other
answer, or none, sends it to the next endpoint. A connection opened before
`enable_session` is covered by its `OPEN`, which only a primary answers `OK`.

The application sees each request answered once, with `replayed` set when
the answer came from a session record. After `E_SESSION_EXPIRED` the
client hands each unanswered request of that session to the caller with
that status, in doubt, and opens a new session for new requests. It never
resends an in-doubt request on the new session: that would be the double
apply this status exists to stop.

## As built

- `open_session()`, `ExecOptions::session` and `seq`;
  `ExecResult::replayed`; statuses `E_REPLAYED_OLD`, `E_NOT_OWNER` and
  `E_SESSION_EXPIRED`. Sessions are `System.Session` objects (type 1)
  found by their ID; only sessions opened by `OPEN` (`client_id` 0 in the
  record) match, so sessions from before the upgrade never do
  (`src/core/session.{h,cpp}`); MUTATE ops and creates are sequenced,
  reads are not (a retried read runs again).
- Wire: kind `OPEN`, `kReqSequenced` (the body starts with
  `{SessionID, seq}`, 24 bytes) and `kRespReplayed`. A sequenced request
  whose body is shorter than that prefix, or names a null session, is
  refused `E_BAD_ARGS`, never run unsequenced (AFR-R-44).
- `net::Client::add_endpoint` and `enable_session`: on a failed
  connection, or an `E_STANDBY` answer, it tries the next endpoint until
  one answers as primary on every shard (see "Client side"), then
  resends every unanswered request in order. Sessions are opened lazily,
  one per shard; requests wait behind the `OPEN`. `net_bench --session
  --endpoint H:P --verify`.
- Session expiry: `Engine::Config::session_ttl_s` (default 3600;
  `snc_server --session-ttl-s`). A primary deletes sessions untouched that
  long just before each checkpoint; the deletes replicate like any other.
  Wall time stays the idle policy, but no pass runs until one TTL of
  `CLOCK_BOOTTIME` has passed since the node started serving as primary:
  armed when recovery ends and rearmed at promotion, so recovery itself
  expires nothing however long it takes, and compared in nanoseconds, so a clock ahead on a promoted standby does not
  expire the sessions a failover's resends need. Expiry is liveness only:
  a resend after it is refused, never run. Tested with a 1 s TTL, and with
  real processes under a clock step and a skewed promotion
  (`experiments/afr_session_expiry/`).
- Request timeout: `enable_session(failover_ms, request_timeout_ms)`
  (default 5000 ms; `net_bench --request-timeout-ms`). A node that leaves a
  request unanswered that long counts as failed, like a broken connection.
  This covers a primary that is alive but cut off: fenced, it acknowledges
  nothing and keeps its connections open. The same timeout bounds each
  blocking step of reconnecting, so a hung node cannot stall the client's
  search for the new primary. A false timeout (a slow but healthy primary)
  costs a reconnect and a resend, never a double apply.

## Results

`bench/run_retries.py`, `bench/results/retries.csv`. The run_failover.py
layout (primary on cores 0-1 with a sync standby on core 2 and
`snc_witness`); one `net_bench` thread on core 3, deposits only, 100K
accounts, 256 in flight, 8 s, `--verify` reading every account at the end.
3 runs each.

| Case | Deposits/s (median) | Checked |
| --- | --- | --- |
| No session | 227K | every account exact |
| Session (sequenced) | 193K (0.85×) | every account exact |
| Session, primary SIGKILLed 3 s in | 266K | 1 failover; 154-370 requests answered from sessions or as already applied; every account exact |
| Session, primary SIGSTOPped 3 s in, resumed after promotion | 223K | 1 request timeout (1 s), 1 failover; every account exact |

- **No deposit was lost or applied twice** across the six failovers:
  1.8-2.1M deposits each, every account at its start plus exactly what
  the client sent it.
- **Sequencing costs 7-15%** here (0.93× in an earlier run of the same
  script, 0.85× in this one; the shared disk is noisy): one 64-byte
  session record logged with each deposit, and a session lookup.
- **Partition:** the stopped primary, resumed once the witness had
  promoted the standby, is fenced: it holds the client's connections open
  and answers nothing. The client gives up on it after its 1 s request
  timeout and moves to the new primary. Without the timeout
  (`--request-timeout-ms 0`) the same run hangs until killed.
- The failover runs are faster because after the kill the promoted node
  runs without a standby. The witness promoted it about 0.52 s after the
  kill; the client was back as soon as the probe saw a primary.
- `tests/test_replication.cpp`: duplicates, older sequences, a misrouted
  request and a repeated create on one engine, kept across a checkpoint and
  restart; and 30K pipelined sequenced deposits with the primary
  SIGKILLed, all resent to the promoted standby, every account exact
  (with a different client ID for the resend, the same test finds accounts
  credited twice).

## Costs and limits

- **WAL bytes.** A sequenced write logs one more small record, the session
  image (about 64 bytes next to a 250-byte account). Unsequenced requests
  pay nothing.
- **Memory.** There is one session object per (client, shard) the client
  wrote to. Sessions idle for longer than a configured time
  (`session_ttl_s`, default one hour) are deleted before a checkpoint. A client
  returning after that gets `E_SESSION_EXPIRED`: its unanswered requests
  are in doubt, and it opens a new session.
- **Slot moves.** Sessions do not move with a slot. A resend that reaches
  the new owner finds no session and is refused `E_SESSION_EXPIRED`: in
  doubt, never applied twice.
- **SessionIDs can be guessed** (lease and sequence); a client that names
  another's session shares its sequence. Out of contract until AFR-D-07.
- **Replayed results are status and version only.** An op whose result
  carries data (a transfer's balance) returns it on the first answer only;
  a replay returns the status. Storing the result would cost its bytes in
  every session record.
- **A shard-count change at restart** moves sessions with their slots,
  like any object. The index finds them on their new owner.

## Tests still worth adding

- Kill mid-retry: the new primary killed again during the resends (needs a
  second witness configuration).
- Sessions across seeding: a standby seeded from a checkpoint holding
  sessions, then promoted, still replays.
