# AFR-R-62: a late first copy runs after its request was refused

Status: **PROPOSED**. Evidence and design only; nothing here is built. A build needs the answers of Codex and Duet, then
cody's go.

Labels: **FACT-RUN** (`experiments/afr_late_copy/`, C++ at `9953f316`), **FACT-SRC** (read in the code there), **EXT** (another
system's documentation), **INF** (inferred, not run).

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
| LC-3 | `net::Client` waits for one answer on **each** shard connection before it resends anything there. Today it does so on shard 0's only (section 3) | Yes |
| LC-4 | No wire, disk or witness change and no flag. The mark lives in memory with the session (section 3) | Yes |
| LC-5 | Build go: one C++ PR with the tests of section 6. Rust must meet the same rule when it has sessions on the wire | After both reviews |

## 1. Evidence (FACT-RUN)

| Run | Current engine | With `newest.patch` |
|---|---|---|
| `net::Client`, one deposit at a time, 5 s request timeout; a relay holds back the first copy, the resend is refused for load, the caller waits 3 s and sends again as new | 2 deposits made, **3 in the balance**, 3 of 3 | 2 in the balance, 2 of 2 |
| The same in TLS mode | **3**, 1 of 1 | 2, 1 of 1 |
| Control: the first copy never arrives | 2, 2 of 2 | 2, 1 of 1 |
| A withdrawal refused for lack of funds, then a deposit by someone else, then the first copy arrives (raw requests, healthy pair, no load) | **withdrawn**, 2 of 2, after the client was told `E_APP` | not run, connection closed, 2 of 2 |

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

**Client (LC-3).** The order in which a node takes two connections is the order in which the client used them only if the node had
taken the first before the client opened the second. A connection can look open to the client while its last handshake
packet is lost, and be taken later. One answer received on a connection rules that out. `net::Client` gets one on shard 0's
connection (`TOPOLOGY`, then the probe), and on another shard's only from `OPEN` or an earlier answer; after a failover it
resends there at once (FACT-SRC, `Client::open`, `fail_over`). It must ask each connection something first. That costs one
round trip per failover, for all shards at the same time.

**Why this is enough (INF).**

1. *Same node.* The refused resend came on connection B and raised the mark. The first copy is on A, which the node took before
   B. When it arrives it is not run.
2. *Copy at the other node.* `net::Client` sends sequenced requests only to a node that has answered its probe as the
   primary. If another node with authority refuses the resend later, the first one has been replaced. It has no authority, so
   it answers `E_STALE` (AFR-R-61), and it can only return through a restart, which ends its connections.
3. *The first copy arrives before the resend.* It runs, and the resend is answered from the session, as today.

**What callers may then rely on.** A refusal that reaches the caller of `net::Client` means that the request was not applied
and will not be. The IN-DOUBT rule that #765 added to `RETRIES.md` and `CORE_CONTRACTS.md` goes, for nodes and clients with this change.

## 4. Rejected

| Alternative | Why not |
|---|---|
| The client treats every refusal of a resent request as in doubt (the text today) | Safe, but each caller must settle it by reading state, and a read cannot rule out a copy still on its way (Codex on #765) |
| Keep the same sequence until the request is accepted | With several requests in flight a later one lands first, and the resend gets `E_REPLAYED_OLD` without having run |
| Record every refusal in the session | A logged, replicated write for each refusal, above all under overload |
| A connection number in the request (SMB) | Works also where section 5's first point applies, but changes the wire contract for both engines and all clients. `ReqHeader` has unused fields, so it stays possible later |
| Open a new session after each reconnect | Resends need the old session to be recognized |

## 5. Not covered

- A client that sends sequenced requests on a connection before any answer on it, or to a node that has not answered as the
  primary. The `same` and `standby` runs of `late_copy.py` do this, and the patch does not stop them (INF, not run).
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
5. After a failover `net::Client` sends nothing on a shard's connection before an answer on it.
6. Mutants: the comparison removed; the mark raised only for accepted requests; the client's wait removed.
7. `net_bench --session` before and after, for the cost.

## 7. Rollout

Either side can go first; answers and formats do not change. The rule holds once the nodes and the client have the change. A new
node with an old client already covers every connection on which the client has had an answer.
