# AFR-R-04: a request overtakes an earlier one from the same caller

Status: **ACCEPTED**, RO-1 to RO-5, with the build go, 2026-12-27 (`docs/handoff/AFR_R04_Owner_Decision.md`).
Rev 2: section 4 answers the holds of both reviewers at `d46956dc`.

Labels: **FACT** (read in the code at `f756aeb`, or run there), **EXT** (another system's documented behaviour,
cited), **INF** (inferred, not run), **UNRESOLVED**.

## 0. Summary and owner decisions

One caller sends two requests to the same object on another core. SNC can run the second one first. If both replace
the same value, both are acknowledged as durable and the **older** value is the one kept: the write the caller issued
last is gone, with no fault, no error and no operator action. Reproduced 100 of 100, three runs, read
back after a SIGKILL and restart (section 2).

The cause is one missing step. Small requests wait in a per-destination batch until the end of the loop iteration;
other requests go straight to the destination's ring, past that batch. The fix is to send the waiting batch first.

| # | Decision | Recommendation |
|---|---|---|
| RO-1 | **The ordering promise (AFR-D-04, AFR-G-19).** Requests from one caller to one owner shard are **executed** in the order they were issued. Answers may come back in another order. A caller is one shard thread's application code or one client connection. Alternatives: per object only, or no promise. | **Yes, per owner shard.** Per object is not enough: an op may change a second object (`OpCtx::local`), and a prototype of the per-object rule still reorders that case (section 4). "No promise" makes the README's and `wire.h`'s "routing is never a correctness requirement" false. |
| RO-2 | **The fix.** Before a request that is not batched, send that destination's waiting batch. `index_lookup` does the same for every shard. A batch's refusals are answered only at the end of the turn (section 4). | **Yes.** A few lines, no format, wire or configuration change. Cost: none measured without direct requests; about 10% on an all-forwarded load with 10% transfers (section 5). |
| RO-3 | **Refused requests.** A request refused before it ran has no place in the order: a later request may run after an earlier one was refused `E_OVERLOADED` by the ring. This covers only refusals that prove the request never ran. A missing answer, or a status that leaves the outcome unknown, proves nothing. A caller that needs the first waits for its answer. | **Yes, as contract text only.** It is today's behaviour on every refusal path. |
| RO-4 | **Record and fix AFR-R-57** (new, found here): when a batch is refused because the ring is full and a completion issues new requests, the batch is corrupted. Requests hang, or the process aborts (section 3). | **Yes, as its own PR, before RO-2,** which sends batches from more places. |
| RO-5 | **Build go** for the two C++ slices of section 6. | **Yes.** |

## 1. The gap, still open

- **FACT.** `Shard::send_request` (`src/core/shard.cpp:1630`) puts a request into `out_batches_[dst]` when batching
  is on (`Engine::Config::batch_remote`, on by default), it is an EXEC, its args are at most 16 bytes and it has no
  `expected_version`. Every other request (CREATE, DELETE, larger args, a version condition) is committed to the
  ring at once. `index_lookup` queries are too.
- **FACT.** A batch is sent when it holds 32 requests, or by `flush_batches()` after the application's turn of the
  loop (`src/core/engine.cpp:149`). Until then every direct request to that shard passes it.
- **FACT.** The register has it as AFR-R-04, **DEFECT**, treatment FIX-IN-C++, and AFR-G-19 as VIOLATED. It was found
  in the 2026-11 audit (D1) and never fixed, because the ordering scope (AFR-D-04) was not decided.

**Who is exposed.**

| Caller | Exposed |
|---|---|
| Application code inside the engine, calling objects on other shards | **yes** |
| A TCP client that pipelines unsequenced requests to a port other than the owner's | **yes**; `wire.h` allows it |
| The shipped `Client` and `ClusterClient` | no for requests on an object: they send to the owner's port, which runs them in order. INDEX is gathered across shards by the port that receives it, and a client's connections to different ports have no common order |
| Sequenced requests | no: a non-owner refuses them `E_NOT_OWNER` |
| A caller that waits for each answer before the next request | no |
| The Rust engine | not today: it has one shard. It needs the RO-1 rule when it gets more |

**Why this gap and not another.** AFR-R-55 needs an undeclared put-back of a data directory, which is out of
contract, and its detector was deferred (BR-4). AFR-R-20 (resend across a slot move) depends on the session work in
#706. AFR-R-15 and R-41 are availability gaps. AFR-R-25 needs a failed allocation; `snc_server` sets no heap limit.
AFR-R-04 needs nothing but default settings.

## 2. Evidence

`experiments/afr_request_order/run.sh BUILD_DIR`, three runs with identical counts (`output_main.txt`). Release build
at `f756aeb`, 4-vCPU VM.

**In process** (`order_inproc.cpp`, 2 shards, durable, a small register type whose `set` replaces the value).
FACT-RUN:

| Two requests in one task, object on shard 1 | Both OK and durable | Older value kept after SIGKILL and restart |
|---|---|---|
| shard 0: `set` 3 bytes, then `set` 35 bytes | 100/100 | **100/100** |
| control: batching off | 100/100 | 0/100 |
| control: issued on shard 1 itself | 100/100 | 0/100 |
| control: both small | 100/100 | 0/100 |

`set(key)` then `index_lookup(key)`: the lookup misses the object 100/100; with batching off, 0/100.

**Real `snc_server` over TCP** (`order_tcp.py`, built-in Account type, two requests in one write). FACT-RUN:

| Pipelined pair | To the other shard's port | To the owner's port, or one at a time |
|---|---|---|
| deposit 100, transfer 100 (balance 0) | transfer refused, no funds: 100/100 | both OK |
| withdraw all, delete | delete refused, not empty: 100/100 | both OK |
| deposit 100, delete (balance 0) | **account deleted**, deposit `E_NOT_FOUND`: 100/100 | deposit OK, delete refused |
| withdraw 100 from Y, transfer 100 X to Y (Y near the maximum) | transfer refused, overflow: 100/100 | both OK |

**Limit of the TCP evidence.** The Account type has no pair of ops that both overwrite the same field with one small
and one large, so the lost write is shown in process only. Over TCP the shown effects are wrong refusals and a
deletion that should have been refused. An application type with such ops behind `snc_server` would lose the write the
same way (INF: the forwarding path is the same `execute` call).

## 3. A second defect on the same path: AFR-R-57

When the ring and its overflow are full, `send_batch` (`shard.cpp:1716`) answers each batched request `E_OVERLOADED`
by calling its completion while it is still reading the batch buffer. A completion may issue new requests. Those are
written into the **same** buffer, over entries not yet answered, and their destination is appended to `batch_dsts_`
while `flush_batches` iterates over it, then cleared.

FACT-RUN (`order_inproc.cpp`, "refused flush", ring of 64 with an overflow of 16 so that it fills quickly, 4 batched
deposits refused):

| New requests issued by each refused one's completion | Result |
|---|---|
| 0 | correct |
| 1 (a plain retry) | the 4 retries are **never sent** after the ring drains; they go out only if the batch later reaches 32 |
| 2 | 4 of 8 requests never answered; when the batch goes out, the process **aborts** ("batched response for unknown request") |

INF: in the last case a request already answered `E_OVERLOADED` is still in the batch, so it runs after its caller was
told it did not. The abort hides it here.

Only application code in the engine is exposed: `snc_server`'s completions send an answer and issue nothing. The
default ring (256 slots plus an overflow of 256 per destination) fills only when the destination falls behind.

## 4. Fix

**RO-2.** In `send_request`, before a request that will not be batched is sent: `send_batch(dst)`. In `index_lookup`,
before its queries go out: `send_batch(d)` for every shard.

**RO-4.** `send_batch` never calls the application. When the ring refuses a batch, it notes the refused pending slots
in a list. `flush_batches`, at the end of the turn, sends every waiting batch, clears the list of destinations, takes
the list of refusals and only then answers them `E_OVERLOADED`. What those completions issue waits for the next turn's
flush.

**What the result promises.** The ring is first in, first out per pair of shards, and the owner runs its messages in
that order (FACT: one producer, one consumer, overflow drained before new entries). So with the batch sent first, the
order of arrival is the order of issue.

**Trying to break it:**

- *The batch is refused, then the direct request gets through.* Both claims happen on one thread with no drain
  between them. While the overflow is at its limit, both are refused (FACT, `sri_claim`, `runtime.cpp:126`; with a
  limit of 0 the ring can drain in between). A request in a **later** turn can run although an earlier one was
  refused. That is RO-3.
- *A completion issues requests during the flush.* It cannot: no completion runs until every send of the turn is
  done. Rev 1 answered refusals inside `send_batch`, and three things broke. Each was run with three shards, A
  healthy and B standing still with a full ring (`order_inproc.cpp`):

  | Case | Rev 1 prototype | Rev 2 prototype |
  |---|---|---|
  | B's refusal retries (Codex 1) | A's request **not sent** while B stays full: the retry goes back on the list and is taken again in the same turn, over a million times in 300 ms | A answered; one retry per turn; B answered once it drains |
  | B's refusal issues a write to A during `index_lookup`, and B drains meanwhile (Codex 2) | the lookup **finds the write issued after it** | the write goes out after the lookup's queries; B, still full, refuses its query, so the lookup returns `E_OVERLOADED` with no IDs |
  | B's refusal issues a small and a direct request to B (found here) | unbounded recursion, **SIGSEGV** | all answered |

  In the second case the lookup is only answered OK because the test sets the overflow limit to 0. With a limit above
  0, B still refuses the lookup's own query, and the lookup returns `E_OVERLOADED` with no IDs in both revisions.
- *A direct request refused by the ring* is still answered inside `send_request`, as today. It is the last step
  there, so nothing is half sent. A completion that retries it at once recurses, today and after the fix.
- *Refusals answered later.* A small request's refusal arrives at the end of the turn, also when the batch reached 32
  earlier. Code that issues until it is refused is stopped by `pending_budget` (131,072 by default) instead of by a
  full batch.
- *Two objects in one op.* The transfer from X to Y above changes Y through `OpCtx::local`. Checking only the target
  misses it: the per-object prototype still refuses the transfer 100/100 (`output_prototype_2.txt`). The per-shard
  rule passes.
- *Follow-ups (`emit`).* Not ordered against requests. AFR-G-20 already says so; unchanged.
- *Requests from two connections, or to two shards.* No order is promised (AFR-G-20).

**Prototype** (`prototype.patch`, throwaway, not proposed for merge): with RO-2 and RO-4 every case in section 2 is
right in 100/100 and every case in section 3 is answered (`output_prototype_1.txt`). `test_execute`, `test_net`,
`test_gauges`, `test_create_ids`, `test_transfer`, `test_intake` and `test_s1_admission` pass. Duet saw `test_intake`
fail once in 8 runs of the rev 1 prototype; 20 runs each of rev 2 and of main all passed. The full suite,
ASan and TSan were not run.

**Alternatives not chosen:**

| Option | Why not |
|---|---|
| Flush only when the batch holds the same target | Wrong for ops that change two objects, and for index lookups |
| Turn batching off | Correct with no code, but costs about 16% where every request is small |
| Let the batch carry larger and conditional requests by pointer | Keeps the order without breaking batches, so it may win back the 10%. More code, in the memory hand-back path. Worth a look only if a real workload shows the cost |
| Document "no order" | Every application must wait for each answer, or lose writes silently |

## 5. Cost

`cost.sh`, `snc_bench` in memory, 4 shards on a 4-vCPU VM, **every** request forwarded, 128 in flight per shard, 5
runs of 1.5 s per point, interleaved. Exploratory. Million ops/s, median (range):

| | main | RO-2 | per object | batching off |
|---|---|---|---|---|
| no transfers | 12.44 (12.1-12.5) | 12.18 (11.8-12.5) | 12.27 (11.9-12.5) | 10.50 (10.2-10.7) |
| 10% transfers | 9.41 (8.8-9.8) | 8.46 (8.1-8.7) | 9.26 (8.9-9.4) | 8.21 (7.9-9.1) |

- Without direct requests the difference is inside the noise.
- With 10% transfers RO-2 costs about 10%, most of what batching gains at that mix.
- Requests that reach their owner directly never take this path, so routed TCP traffic should not change (INF).

**The fix as built** (`cost.py`, against slice 1, 7 runs a point, same VM, `output_cost_fix.txt`), million ops/s, median:

| | slice 1 | slice 2 | |
|---|---|---|---|
| in process, own shard only, no transfers (24 runs) | 22.46 | 22.43 | inside the noise |
| in process, own shard only, 10% transfers | 12.82 | 13.42 | inside the noise |
| in process, all forwarded, no transfers | 12.85 | 12.43 | inside the noise |
| in process, all forwarded, 10% transfers | 8.84 | 8.06 | about -9% |
| TCP, sent to the owner, 10% transfers | 3.41 | 3.51 | inside the noise |
| TCP, sent to any shard, 10% transfers | 2.15 | 2.12 | inside the noise |

So routed traffic does not change (FACT-RUN here, INF above).

Not measured: other mixes and depths, durable mode, more than 4 shards, the R640.

## 6. Build plan (only after RO-5)

1. **PR 1, AFR-R-57:** the refused-batch fix, with these tests: 0, 1 and 2 new requests per refusal; and three
   shards with B full and retrying, where A must be answered in that flush and B's retry must wait for the next turn.
2. **PR 2, AFR-R-04:** flush before a direct send and before an index lookup. Tests: the four TCP pairs and the
   in-process pairs of section 2, the lookup and recursion cases of section 4, each failing with the flush removed. Contract text for G-19 and RO-3, the register,
   `CROSSCORE.md`, and the section 5 benchmark repeated on the real change.

Each needs Codex and Duet at the exact head, then cody's merge tap. No upgrade step: nothing on disk or on the wire
changes.

## 7. Prior art (ideas only, nothing adopted)

| System | Rule (EXT) |
|---|---|
| MPI [1] | Messages between one sender and one receiver do not overtake each other when both match the same receive |
| Erlang [2] | "if an entity sends multiple signals to the same destination entity, the order is preserved" |
| Apache Pekko, the Akka fork [3] | "for a given pair of actors, messages sent directly from the first to the second will not be received out-of-order" |
| Kafka producer [4] | Several requests in flight may be reordered when one fails and is retried, unless idempotence is on. The same shape as RO-3 |
| Orleans [5] | Its delivery-guarantees page promises delivery semantics and does not mention order |

MPI, Erlang and Pekko promise order per sender and receiver, with no exception for message size or kind. RO-1 is that
rule with the owner shard as the receiver.

1. https://www.mpi-forum.org/docs/mpi-5.0/mpi50-report/node70.htm
2. https://www.erlang.org/docs/23/apps/erts/communication.html
3. https://pekko.apache.org/docs/pekko/1.1/general/message-delivery-reliability.html
4. https://kafka.apache.org/39/configuration/producer-configs/
5. https://learn.microsoft.com/en-au/dotnet/orleans/implementation/messaging-delivery-guarantees

## 8. Unresolved

- The lost write over TCP is inferred, not run (section 2).
- "Refused but applied" in AFR-R-57 is inferred (section 3).
- Whether any real workload mixes direct and batched forwarded requests enough to feel the 10%.
- The one `test_intake` failure Duet saw (section 4). Its output was not kept.
