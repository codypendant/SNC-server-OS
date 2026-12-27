# AFR-R-61: a cut-off primary's refusal makes a client apply a request twice

Status: RA-1 to RA-4 **accepted**, RA-5 deferred, RA-6 build go, by cody on 2026-12-27
(`docs/handoff/RA_Stale_Refusal_Owner_Decision.md`). **Built:** the change of section 4 and the tests of section 7. Sections
1 and 2 describe the engine before it.

Labels: **FACT-RUN** (run here, `experiments/afr_stale_refusal/`, C++ at `07c3c2e2`, whose engine and tools are those of
main `2e47afb2`), **FACT-SRC** (read in the code at that commit), **EXT** (another system's documentation, cited),
**INF** (inferred, not run), **UNRESOLVED**.

Rev 2 answers Codex's HOLD at `4b11e1e0` (#760 comment 8127940247), which accepts the evidence. Changed: the near-create check
covers a request sent to the wrong shard too (section 4, reproduced), the RA-3 promise is limited (section 5), and the
create runs are labelled.

## 0. Summary and owner decisions

After a failover, one deposit can land twice, and one create can make two objects. The old primary is cut off from its
standby and the witnesses, but clients still reach it. When it has a long queue of unfinished transfers it answers
"too busy" before it checks whether it is still allowed to answer. "Too busy" tells the client that the request was not
applied, so the client sends it again as a new one. The new primary may have applied it already.

The fix is to check the authority first, as the lease design asks. The node then answers `E_STALE`, and the client
sends the *same* request to the new primary, which recognizes it.

| # | Decision | Recommendation |
|---|---|---|
| RA-1 | Record this as defect **AFR-R-61** against AFR-G-08 and AFR-G-60 (invariant 18). | Yes |
| RA-2 | The rule: a primary shard without authority gives a sequenced request no answer that depends on its load, its sessions or its map. It answers `E_STALE`, or `E_NOT_OWNER` for the wrong shard (section 4). | Yes |
| RA-3 | No change to `net::Client`. Its primary probe takes the same path, so the node's fix corrects it. Correct two texts: `RETRIES.md` states when a plain `E_OVERLOADED` may be sent, and `CORE_CONTRACTS.md` stops contradicting it (section 5). | Yes |
| RA-4 | Rollout: one node at a time, standby first, no cutover. The pair is covered once both nodes run the fix (section 6). | Yes |
| RA-5 | Pairs without witnesses and async pairs have no authority to check. They keep the gap, under AFR-R-10 and R-11. | Defer |
| RA-6 | Build go: one C++ PR, three conditions in `src/core/shard.cpp`, with the tests of section 7. | Yes |

**What the fix touches.** No client, replication or witness protocol change; no disk format, flag or exit status
change; no witness change. One accepted text is made true, not changed: lease design 5.1 (PL-1). C++ only: Rust has no
replication, and must meet the same rule when it does.

## 1. What happens (FACT-SRC)

A shard with more than 1,024 follow-ups in flight (`kEmitBacklog`) refuses new client work. That gate runs in
`Shard::execute` and `Shard::followups_refuse`, before `run_exec` and `run` check `authorized()`:

| Path without authority | Answer today | Lease design 5.1 |
|---|---|---|
| Sequenced deposit, below the gate | `E_STALE` | `E_STALE` |
| Sequenced deposit or create not seen here, above the gate | **`E_OVERLOADED`** | `E_STALE` |
| Resend already applied here, above the gate | `OK` + replayed | `E_STALE` |
| Resent create next to an object of this shard, at any load | `OK` + replayed | `E_STALE` |
| Sequenced create next to an object of this shard, session not held here, at any load | `E_SESSION_EXPIRED` | `E_STALE` |
| Sequenced create next to an object of another shard and another group, at any load | `E_MOVED`, from its old map | `E_STALE` |
| Sequenced deposit, session not held here, above the gate | `E_SESSION_EXPIRED` | `E_STALE` |
| Delete, above the gate | `E_OVERLOADED` | `E_STALE` |
| `net::Client`'s "are you the primary" probe, above the gate | **`E_OVERLOADED`**, taken as yes | `E_STALE` |

A plain `E_OVERLOADED` promises "not applied; send it as a new request" (`RETRIES.md`). A node can promise that only
while no newer primary can have applied the request. That is what the authority check establishes.

**What it takes.**

1. The primary loses its standby and the witnesses, while clients still reach both nodes.
2. More than 1,024 follow-ups on one of its shards. One shard starts at most 1,024 (`exchange_budget`), so this needs
   follow-ups of another shard too: transfers in both directions at the moment of the cut are enough. They stay in
   flight, because nothing they wait for can become durable on two copies.
3. A client first sends a request to the new primary, gets no answer, and returns to the old one.

**The two-copy rule makes step 3 common.** Since AFR-R-58 the new primary answers no write until the failed node is
back, so every client times out there and tries the old one again. Before it, the new primary answered after
`--replica-timeout-ms`, and only a lost answer led back. The defect itself is older: it is present before AFR-R-58.

## 2. Evidence (FACT-RUN)

Real processes, two shards, `test_health.py`'s pair with three witnesses. "Arranged": shard 0's link is lost 0.2 s before
the others and shard 0 starts few transfers itself, so it goes over the gate and the new primary does not. "Plain":
all links are lost together under transfers both ways. The caller uses `net::Client`, makes a new 1 cent deposit every
200 ms on two accounts, and sends a plainly refused one again as new. Balances are read once the failed node is back, so they are on two
copies.

| Engine and cut | Runs | Old primary says "overloaded" to the probe | A request timed out on a node | Both | Runs with extra deposits |
|---|---|---|---|---|---|
| Current engine, arranged | 12 | 11 | 9 | 9 | **8** (15 to 44 extra on about 76 made) |
| Current engine, arranged, TLS | 8 | 8 | 6 | 6 | **6** (43 to 44 extra on about 76 made) |
| Current engine, plain cut | 16 | 8 | 6 | 3 | **3** (15 to 42 extra on about 76 made) |
| Before AFR-R-58 (`132b1adc`), arranged | 12 | 12 | 0 | 0 | **0** |
| Before AFR-R-58, plain cut | 16 | 3 | 0 | 0 | **0** |
| Scratch fix, first shape, arranged | 12 | 0 | 10 | 0 | **0** |
| Scratch fix, second shape, arranged | 12 | 0 | 7 | 0 | **0** |
| Same, TLS | 4 | 0 | 4 | 0 | **0** |
| Scratch fix, rev 2 (section 4), arranged | 6 | 0 | 3 | 0 | **0** |

Every run with extra deposits had both conditions, and 17 of the 18 runs with both had extra deposits. The scratch fix
removes the first condition. The engine before AFR-R-58 never had the second.

By hand, one step at a time, on the current engine, in TLS, and on the engine before AFR-R-58: a deposit applied by the new
primary, refused by the old one and sent again as new raised the balance by 2. A create did the same and left two
objects, 5 of 5 in the dedicated `main_create`, `tls_create` and `old_create` runs (3, 1 and 1). On the older engine the
new primary had answered `OK`, so there the lost reply is simulated. With the scratch fix the old primary answered `E_STALE` each time.

**Severity: double issue, high.** Not two primaries (the old one applies nothing), and not loss: a replayed `OK` waits for
the standby's durable acknowledgement. In 4 races of 12 sessions across a cut, 504 creates were confirmed and none was
missing on the new primary; a create held only by the old primary was never confirmed.

**Also seen:** a client whose requests are all refused does not try the other node, because a refusal counts as progress
(up to about 50,000 refusals in 13 s). On the old primary the fix ends that (INF). On a new primary that inherited the
backlog it goes on, and there the refusals are true.

## 3. Prior art (EXT)

- **Raft** (Ongaro and Ousterhout, extended version, section 8): a server that is not the leader rejects the request and
  names the leader it knows. Before it answers a read, the leader exchanges heartbeats with a majority, to be sure that it has not been
  deposed. Clients give each command a serial number, and a repeated one is answered without running again.
  <https://www.cs.bu.edu/~jappavoo/jappavoo.github.com/451/papers/raft-extended.pdf>
- **RIFL** (Lee et al., SOSP 2015, sections 3 and 4.4): the completion record must be on the server that handles the
  retry, and moves with the object. <https://web.eecs.umich.edu/~manosk/assets/papers/rifl.pdf>

SNC has both parts: the authority (the lease) and the record (the session, replicated with the object). The defect is
an answer given before either is consulted by a node that no longer holds the current record.

## 4. The rule and the change (RA-2)

A sequenced request at a shard without authority falls through to the check that already exists. Three conditions:

| Where | Change |
|---|---|
| `Shard::execute`, the backlog gate | the gate applies only with authority; without it `run_exec` answers `E_STALE` |
| `Shard::followups_refuse` | the same; `run` answers `E_STALE` |
| `Shard::create`, a sequenced create near an object | `E_STALE` without authority, whichever shard owns the object, before the session and the group map are read. The replay itself stays with the owner shard |

The third must read the authority **once**. Read twice, a lease ending in between would skip both the replay and the
refusal and answer `OK` for a create that never ran. The exact lines tested are in
`experiments/afr_stale_refusal/authority-first.patch`; it is a probe, not a proposed diff.

**Run (`wrong_shard.cpp`):** a clustered engine without authority, a near-create and a deposit, to the right and the wrong
shard, for a slot served here and one served elsewhere. Today the near-create answers `E_SESSION_EXPIRED` twice, `E_NOT_OWNER` and `E_MOVED`.
With the patch it answers `E_STALE` four times. With authority held, all eight answers are the same before and after.

Checked and left alone (FACT-SRC):

- `withdrawn_` and the standby role are already checked before the gate.
- `E_NOT_OWNER` before the check is safe: the client sends the same sequence to the owner shard (AFR-G-60).
- The admission limits inside `run_exec` and `open_session` come after the authority check.
- Limits on forwarded work (`pending_refuse`, `owner_refuses`) meet only unsequenced requests. Those have no identity,
  so an unanswered one is in doubt wherever it is sent again.

**Why this is enough for AFR-R-61 (INF).** With authority at time `c`, no newer primary has answered or applied a client
request before `c`, because promotion waits out every grant (lease design 5.3). So a refusal at `c` is true of the past. Without
authority the shard makes no claim. It says nothing about an earlier copy that arrives **after** `c`: that is AFR-R-62
(section 8). Under witnesses a serving primary always has a sender, so `authorized()` always checks: `--witness` needs
`--replica-of`, and both the start and the promotion of such a node create it (FACT-SRC).

The third condition closes a false refusal (`E_MOVED`, `E_SESSION_EXPIRED`) and brings the replay under lease design 5.1. No
double apply was shown for the replay itself: the `OK` it gave was true.

**Rejected.**

| Alternative | Why not |
|---|---|
| The client sends a refused request again with its old sequence | With several requests in flight a later one lands first, and the resend is answered `E_REPLAYED_OLD`, which a client takes as applied: a lost request |
| The client treats every plain `E_OVERLOADED` after a failover as in doubt | Turns ordinary load into doubt for every caller, and every client must be upgraded |
| Raise or drop the backlog gate | It bounds memory, and the near-create path stays |
| Only fix the client's probe | Other clients, and a client that is already connected, still get the false refusal |

## 5. What the texts must say (RA-3)

- `RETRIES.md`: for a pair with witnesses, a node without authority never answers a sequenced request `E_OVERLOADED`. It answers `E_STALE`,
  and the client resends the same request elsewhere. So a plain `E_OVERLOADED` is not a statement by a primary that
  has been replaced. It also says when a refused request may be sent as new: only if no earlier
  copy of it is unanswered. Otherwise it is in doubt (AFR-R-62, section 8).
- `CORE_CONTRACTS.md` says of `E_OVERLOADED` "resend the same sequence", while `RETRIES.md` and `net::Client` use a new
  one. The first is safe only if the session sent nothing later. Say so. Its `E_STALE` row says "standby read"
  only; since the primary lease a primary sends it too, for writes as well.
- `net::Client` already fails over on `E_STALE`, both from the probe and from a request.

## 6. Rollout (RA-4)

Mixed versions interoperate: `E_STALE` is an answer both nodes and clients already know. An old node that becomes the cut-off
primary still has the defect, so the pair is covered only when both run the fix. Upgrade the standby, wait for READY, then the
primary. Clients need no upgrade. Until then no setting avoids it: `kEmitBacklog` is fixed, and leaving the exchange
budget lower (`SNC_EXCHANGE_BUDGET`) helps only if all shards together stay below 1,024 (INF).

## 7. Tests

- `test_two_copy` `t11`, in plain and TLS mode: node 0 is cut off with more than 1,024 follow-ups on shard 0 (read from
  `GAUGES`). The probe, a read, a new deposit, a resend, a deposit without a session or with one not held, a create, a
  near-create (new, resent, session not held) and a delete all answer `E_STALE`, before and after node 1 is promoted.
  The new deposit and the new near-create then go to node 1, the same sequences until each is answered `OK`: the balance
  went up once, and a resend of the create names the same object. Whether node 1 ran them before node 0 rejoined is not checked.
- `test_resend_refusals`: a clustered engine without authority, near-create and deposit, right and wrong shard, slot
  served here and elsewhere; then the same with authority, each with its own refusal.
- With authority above the gate, a new request is still refused and a resend still gets its answer (`test_transfer`).
- Each of the three conditions removed is caught: the first two by `t11`, the third by both. `t11` fails on the engine
  before the change.

## 8. Not covered

- Without witnesses (a static pair, `--accept-acked-write-loss`) and in async mode `authorized()` is always true (RA-5).
- **AFR-R-62, open (FACT-RUN, `late_copy.py`):** the first copy of a deposit is held back by a relay, as a slow network would.
  Its resend is refused as overloaded by a primary **with** authority. The load passes, the copy arrives and runs, and the
  request sent again as new runs too: two deposits for one, 3 of 3. The same with the copy sent to the standby and
  delivered after its promotion, 3 of 3. If the new request is applied first, the copy gets `E_REPLAYED_OLD` and nothing doubles,
  3 of 3. This fix neither causes nor closes it, and it needs no failover. Run with raw requests, not with
  `net::Client`; how often it happens is not known.
- **With** authority, a sequenced request sent to the wrong shard can still get `E_OVERLOADED` above the gate, or `E_MOVED` for a near-create, before
  `E_NOT_OWNER` (FACT-SRC, the second also run). `net::Client` sends each session's requests to its own shard, so no
  double apply is known. It is not part of this failover defect.
- Not run: clustered groups with real processes, a real network partition between machines, the R640.
