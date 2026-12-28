# AFR-R-62: a late first copy runs after its request was refused

Status: **BUILT IN C++**. LC-1 to LC-5 accepted by cody on 2026-12-27 (`docs/handoff/LC_Late_Copy_Owner_Decision.md`). Sections 0 to 7
are the design as accepted; section 8 says what was built and what it showed.

Labels: **FACT-RUN** (`experiments/afr_late_copy/`, C++ at `9953f316`), **FACT-SRC** (read in the code there), **EXT** (another
system's documentation), **INF** (inferred, not run).

Rev 2 answers Codex's HOLD at `b6a43804` (#767 comment 8129621016), which accepts the evidence. "One answer on each
connection" was not enough: a standby answers `TOPOLOGY` too. The counterexample was run and is right (section 1). LC-3 now asks for
a role probe on each connection, and section 3 point 2 is argued per connection. Checking that also showed that today's probe
cannot tell a clustered standby with reads on from a primary, so LC-3 names another one.

## 0. Summary and owner decisions

A client sends a request, gets no answer, connects again and sends the same request again. The node refuses that second
copy, for load or for a business reason, and the client is told "not applied". The first copy is still on its way. When it
arrives it runs. If the client has sent the request again as new, it is applied twice. If the client gave up, it is applied
although its caller was told that it was not. No failover is needed.

The proposed fix: a shard runs a session's requests only from the newest connection that has used the session, and closes an
older one that sends more.

| # | Decision | Recommendation |
|---|---|---|
| LC-1 | Widen AFR-R-62 from "refused for load" to **every refusal the session does not record**: `E_APP`, `E_NOT_FOUND`, `E_VERSION_CONFLICT`, `E_MIGRATING` and `E_OVERLOADED` | Yes |
| LC-2 | The rule: per shard, a session belongs to the newest connection that has sent a sequenced request in it. A request from an older one is not run, and that connection is closed (section 3) | Yes |
| LC-3 | `net::Client` sends a role probe, a `DELETE` without a target, on **each** shard connection, and sends nothing sequenced there until the answer shows that this node serves as a primary. Today it probes shard 0's only, with a request that some standbys answer like a primary (section 3) | Yes |
| LC-4 | No wire, disk or witness change and no flag. The mark lives in memory with the session and is not replicated; LC-3 covers the other node (section 3) | Yes, with LC-3 as revised |
| LC-5 | Build go: one C++ PR with the tests of section 6. Rust must meet the same rule when it has sessions on the wire | After both reviews |

## 1. Evidence (FACT-RUN)

| Run | Current engine | With `newest.patch` |
|---|---|---|
| `net::Client`, one deposit at a time, 5 s request timeout; a relay holds back the first copy, the resend is refused for load, the caller waits 3 s and sends again as new | 2 deposits made, **3 in the balance**, 3 of 3 | 2 in the balance, 2 of 2 |
| The same in TLS mode | **3**, 1 of 1 | 2, 1 of 1 |
| Control: the first copy never arrives | 2, 2 of 2 | 2, 1 of 1 |
| A withdrawal refused for lack of funds, then a deposit by someone else, then the first copy arrives (raw requests, healthy pair, no load) | **withdrawn**, 2 of 2, after the client was told `E_APP` | not run, connection closed, 2 of 2 |
| The same withdrawal, but its first copy went to the **standby**, on a connection that had answered `TOPOLOGY`, and arrives after that node is promoted | **withdrawn**, 2 of 2. A role probe on that connection had answered `E_STANDBY` | not run: the mark is on the other node, so the patch alone cannot stop it (INF) |

`test_two_copy` `t7a`, `t8` and `t11` pass with the patch. No other suite was run with it.

**What it takes.** The first copy must be delayed longer than the client's timeout and then still arrive, in the time between
the refusal and the next applied request of the session. A later sequence closes the window: the copy is then answered
`E_REPLAYED_OLD` (`experiments/afr_stale_refusal/late_copy.py`, `order`). So a caller with one request at a time is exposed,
and a busy one much less. The runs arrange the delay; how often a real network does it is not measured.

**Why the session does not catch it (FACT-SRC).** Only an applied mutation moves `last_seq` (`record_session`). A refusal leaves
no trace, so the node takes the late copy for a request it has never seen.

## 2. Prior art (EXT)

- **ZooKeeper** describes this case under `SessionMovedException`: a client's request is delayed in the network, the client times
  out and connects to another server, and then the delayed packet arrives. The old server sees that the session has moved and
  closes the old connection. <https://zookeeper.apache.org/doc/r3.9.0/zookeeperProgrammers>
- **SMB 3** puts a channel sequence number in each request. The client raises it after a disconnect, the server
  remembers the highest per open file, and a write with a lower one fails with `STATUS_FILE_NOT_AVAILABLE`.
  <https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-smb2/e3bc2d8f-d83d-41d9-a2a7-1edd60ca6eb2>

Both tie the session to its newest channel. SMB carries the order in the request; ZooKeeper keeps it at the server. SNC can do
as ZooKeeper does without a wire change, because each session belongs to one shard, which takes its connections itself.

## 3. The change

**Node.** Each shard numbers its client connections in the order it takes them. With each session it holds, it keeps, in
memory only, the highest number that has sent a sequenced request in it. For a sequenced request, before anything else looks at it:

- from a connection with a lower number: do not run it, close that connection;
- otherwise: raise the mark, then go on as today, also if the request is then refused.

The mark is not kept for a session the shard does not hold: such a request runs nothing (`E_SESSION_EXPIRED`), and marks for
made-up sessions would let a client fill the memory. It goes when the session goes. It is not logged or replicated:
a restart ends every connection. The scratch patch keeps a plain map for all sessions, which the build must not.

**Client (LC-3).** After each connect, `net::Client` sends a `DELETE` without a target on every shard's
connection, not only on shard 0's, and holds back sequenced requests on each until it is answered. It replaces today's probe:

| Answer on the connection | The client |
|---|---|
| `E_STANDBY`, `E_STALE`, `E_FENCED`, no answer in time, or the connection closed | drops **all** its connections to this node and tries the next one, as today |
| any other status | uses this connection |

The answer proves two things:

- **Order.** The node had taken this connection before the client opened a later one. Without an answer it may not have: a
  connection can look open to the client while its last handshake packet is lost, and be taken later.
- **Role.** `Shard::remove` checks its role before anything else, so any other answer comes from a process that was serving as
  a primary while this connection was open.

**Why a `DELETE`.** `TOPOLOGY` is answered by a standby too. So, in one case, is today's probe (`EXEC`, op 0): a standby with
`--standby-reads` goes past the role check for the sake of reads, and in a clustered group that does not serve the null target's slot it answers
`E_MOVED`, exactly as its primary does (FACT-RUN, `probe.py`: 2 groups, 2 shards each). In the same run the `DELETE` got `E_STANDBY` from all four
standby shards and `E_NOT_FOUND` or `E_MOVED` from the four primary shards. No object has the null ID, so it deletes nothing, and nodes of
today already answer it.

It costs one round trip per connect, for all shards at the same time.

**Why this is enough (INF).**

1. *Same node.* The refused resend came on connection B and raised the mark. The first copy is on A, which the node took before
   B. When it arrives it is not run.
2. *Copy at the other node.* The first copy is on connection A to node X, and node Y refuses the resend with authority. X answered
   the probe **on A** as a primary, and Y has authority, so X was replaced, before that answer or after it. Within one process a role only goes from standby to
   primary to withdrawn (FACT-SRC: `promote`, `withdraw`), so X cannot be promoted again without a restart, and a restart ends A.
   Until then X has no authority, and answers `E_STALE` or `E_STANDBY` (AFR-R-61). A restart of X between two of the client's connects
   changes nothing: each connection has its own answer, and one opened to X as a standby gets `E_STANDBY`.
3. *The first copy arrives before the resend.* It runs, and the resend is answered from the session, as today.

**What callers may then rely on.** A refusal that reaches the caller of `net::Client` means that the request was not applied
and will not be. The IN-DOUBT rule that #765 added to `RETRIES.md` and `CORE_CONTRACTS.md` stays until both sides are built and tests 1 to 6
of section 6 pass. After that it goes only for nodes and clients with this change; any other client keeps it.

## 4. Rejected

| Alternative | Why not |
|---|---|
| The client treats every refusal of a resent request as in doubt (the text today) | Safe, but each caller must settle it by reading state, and a read cannot rule out a copy still on its way (Codex on #765) |
| Keep the same sequence until the request is accepted | With several requests in flight a later one lands first, and the resend gets `E_REPLAYED_OLD` without having run |
| Record every refusal in the session | A logged, replicated write for each refusal, above all under overload |
| A connection number in the request (SMB) | Works also where section 5's first point applies, but changes the wire contract for both engines and all clients. `ReqHeader` has unused fields, so it stays possible later |
| Replicate the mark | A durable write per reconnect, session and shard, and a copy can still arrive before it lands |
| A promoted node closes every connection it took as a standby | Would also protect clients without LC-3, but must catch connections still queued or in a TLS handshake. Not needed with LC-3; possible later |
| Open a new session after each reconnect | Resends need the old session to be recognized |

## 5. Not covered

- A client without LC-3, on a connection that did not answer the probe as a primary: the `standby` run above, and the `same`
  and `standby` runs of `late_copy.py`. Such a client keeps the IN-DOUBT rule.
- Two connections that use one session at the same time. The protocol already asks for one ordered connection per session and shard;
  with this change the older one is closed.
- Unsequenced requests, which have no identity.
- `ClusterClient` sending a request to another group as new work (`CORE_CONTRACTS.md` section 7, D-3).
- Not run: a real network that delays packets, a move of a slot between groups, separate machines, the R640. The cost of the
  check on each sequenced request is not measured.

## 6. Tests for the build

1. `net::Client` through a relay, as in `late_client.py`, plain and TLS: one deposit, applied once.
2. A refusal of each kind in LC-1, then the first copy on the older connection: not run, connection closed.
3. The first copy arrives before the resend: applied once, the resend `replayed`.
4. A session's marks go with the session, and made-up sessions leave none.
5. Codex's case, with `net::Client`: node X restarts as a standby between the client's connects to shard 0 and shard 1. The client must
   send nothing sequenced on shard 1's connection and go to the other node. Then the late delivery across X's promotion, as in
   `late_refused.py standby`: applied once or not at all, as the client was told.
6. Controls: a healthy reconnect resends everything and each request is applied once; the probe is accepted on every shard of a
   primary that is healthy, above the follow-up gate, or does not serve the null target's slot, and refused by every shard of a
   standby, with reads on or off, clustered or not (`probe.py`).
7. Mutants: the comparison removed; the mark raised only for accepted requests; the probe on shard 0 only; `TOPOLOGY` or
   `EXEC` op 0 in place of the probe.
8. `net_bench --session` before and after, for the cost.

## 7. Rollout

Either side can go first; answers and formats do not change. The rule holds once the nodes and the client have the change. A new
node with an old client already covers every connection to the same node on which the client has had an answer.

## 8. As built (2026-12-27)

- **Node.** `Shard::newest_connection`, called by the socket front end for every sequenced request before anything else. The marks
  are a map per shard, only for sessions it holds. The expiry pass, the only thing that deletes a session on a primary, drops the
  marks of the sessions it removed. `ShardStats::session_marks` counts them.
- **A standby keeps no marks.** It refuses every sequenced mutation with `E_STANDBY` or `E_STALE`, which no client may take as final, and it runs no expiry pass
  that would drop them.
- **Client.** Stricter than section 3's table: only `E_NOT_FOUND`, `E_MOVED`, `E_MIGRATING` and `E_OVERLOADED` are a primary's answers.
  Any other status, a frame that is not the answer to this probe, or one that does not arrive whole counts as "not a primary".
- **`enable_session` after `connect`.** That connection was not probed, but its first sequenced request waits for the shard's `OPEN`, and
  only a primary answers that `OK`, on the same connection.

| Check | Result (FACT-RUN) |
|---|---|
| Section 6, tests 1 to 6 | `tests/test_late_copy.cpp` (in one process; the refusal `E_OVERLOADED` and the standby of a real pair, plain and TLS, in `test_two_copy` `t12`) |
| Mutants, test 7 | 13 of 13 caught: no comparison; mark never raised; mark raised only for accepted requests; marks for unknown sessions; no sweep; an answer instead of a close; probe on shard 0 only; answers not awaited; `TOPOLOGY`; `EXEC` op 0; body unread; frame unchecked; other statuses accepted |
| Cost, test 8 (`cost.py`: one shard in memory, 2 clients, 6 pairs of 3 s runs) | median new/old 0.998 for deposits, 1.007 for reads; single runs vary by about 15%, so a cost of a few percent would not show |

**Differences from section 6.** Late delivery to a promoted standby (test 5's second half) is not run with `net::Client`, because it
sends nothing sequenced there: `test_late_copy` shows that it refuses a clustered standby with reads on. `late_refused.py standby`
still shows what a client without the probe gets.
**Not measured.** The cost with many sessions per shard, where the lookup leaves the cache.
