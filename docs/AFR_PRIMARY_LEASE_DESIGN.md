# AFR-R-09: a primary lease so a cut-off primary stops answering (design, PROPOSED)

Status: **PROPOSED**, revision 3, docs only. Nothing here is accepted or authorized. No engine, witness, wire or format code
changes until Codex and Duet clear this design and cody answers section 9.

Authority: cody asked "what's next?" (2026-12-23 16:30 UTC). The coordinator chose this step under its standing
autonomy for docs and analysis: verify the register, then design the smallest fix for the top open gap. The direction
it builds on is cody's conditional acceptance of AFR-D-01, term-scoped primary leases
([handoff/PR148_Owner_Decisions.md](handoff/PR148_Owner_Decisions.md) section 1,
[AFR_001_CORE_DECISIONS.md](AFR_001_CORE_DECISIONS.md) section 5). This document is the first concrete design for the
current C++ pair under that direction. It does not freeze D-01.

Labels:
- **FACT-SNC**: read in this repository at `31d144bd`, cited by file and line.
- **FACT-RUN**: observed in a run recorded under `experiments/afr_stale_reads/`.
- **EXT**: read in another project's primary source; the link is given.
- **INF**: argued here, not tested.
- **HYP**: a guess that needs a measurement or a test.

Revision 1 applies an independent adversarial review of revision 0 (eight findings, section 12): L is a constant, the
gate covers only sync pairs with witnesses, a primary without authority runs no follow-ups, running alone (A2) comes
from the witnesses' NOT READY answer instead of the shard's degraded state, every lease comparison moves to one clock,
pings go ahead of data, and the start wait covers offline promotion.

Revision 2 answers Codex's HOLD at `14483cbf` (section 12): SNCREPL5 now names only the complete protocol, so the
lease, the gate and both waits land in one slice; an upgrade is a coordinated cutover (5.6); B2's test checks
admission order instead of reply arrival; the reproducer fails on any unexpected balance.

Revision 3 answers Codex's re-review at `121f30f3`: a refused handshake does not make the group NOT READY, so the
cutover quiesces both old nodes and treats a promotion decided meanwhile as a normal failover (5.6).

## 1. Result

- **The gap is open and reproduced** (FACT-RUN, 3 of 3 runs at `31d144bd`). A sync pair with three witnesses, the
  reference configuration. Every path to the primary is cut except one client. The witnesses promote the standby in
  about 1.1 s, and the new primary acknowledges a deposit of 1000 on each of 20 accounts. For the next 3 s the old
  primary answers every read OK with the old balance: about 42,600 stale reads per run, none refused. It still
  reports `role=p`.
- **The design (section 5):** the standby grants its primary a lease on every heartbeat it answers, and promises not to
  serve as primary until that grant has run out. In a sync pair with witnesses, each primary shard answers a client
  and runs follow-ups only while it holds an unexpired lease from its standby, or while the witnesses have answered
  OK to its NOT READY at its term. A promoted node waits out its own last grant before it answers anything. A started
  node waits one lease length first.
- **Cost:** one 16-byte frame and one 32-byte ack per shard every L/4 (L = 1 s, fixed). One clock read per client op.
  A replication wire version (SNCREPL5). After a promotion, one witness round before the new primary answers, plus up
  to L when only the primary-witness path was cut. One second at every start of a replicated node. Reads now stop with
  writes while a lost standby is being granted away.
- **What it closes:** AFR-R-09 in the reference configuration, and the stale-read residue of AFR-R-12. AFR-G-28 and
  AFR-G-33 hold there under the clock contract of AFR-G-46.
- **What it does not close:** async pairs (AFR-R-10), pairs without witnesses (AFR-R-11), an unguarded `PROMOTE`
  (AFR-R-13), status reporting (AFR-R-14), and clocks or pauses outside AFR-G-46 (section 7).
- **Six decisions for cody** (section 9), each with one recommendation. **Two build slices** (section 10), none
  started.

## 2. What is open today (verified at `31d144bd`)

Register check, in the reference configuration (sync pair, witnesses), ranked by consequence:

| Row | Gap | State at `31d144bd` | Why it ranks where it does |
|---|---|---|---|
| **AFR-R-09** | A cut-off primary answers reads after a new primary acknowledged writes | **OPEN**, FACT-RUN (section 3) | Wrong answers in the reference configuration; no operator error needed |
| AFR-R-12 | Fencing is in memory only | OPEN. With witnesses its residue is stale reads (register row, QA 2 N6) | Same root as R-09 |
| AFR-R-14 | A resumed old primary reports `role=p` | OPEN (FACT-RUN: `old_role` stays `p` in section 3) | Observability |
| AFR-R-13 | `PROMOTE` has no term guard | OPEN: the admin verb checks only that the node is a standby (`tools/snc_server.cpp:1766-1770`) | Needs an operator mistake or a forged admin request |
| AFR-R-10 | An async standby is promoted automatically and loses acknowledged writes | OPEN: `tests/test_async_failover.py:236-241` asserts the loss | Silent loss, but only in the async configuration, outside the reference |
| AFR-R-11 | A sync primary without witnesses degrades alone after `replica_timeout_ms` (default 2000, `include/snc/snc.h:402`) | OPEN: `degrade_gate` is set only with `--witness` (`tools/snc_server.cpp:671`, `src/core/engine.cpp:975`) | Two writers need an operator `PROMOTE` too; outside the reference |

AFR-R-10 and AFR-R-11 lose acknowledged writes, which outranks a stale read. They are left out here because both sit
outside the reference configuration that the harness and the register's dispositions use ("KNOWN-VIOLATION; harness
uses only the reference configuration", `docs/SNC_GUARANTEES.md`), and because their fixes are start-up refusals, not
a design (decision PL-6 recommends a separate small slice).

The mechanism of R-09 (FACT-SNC):
- On a primary the only client gate in `run_exec` is `withdrawn_` (`src/core/shard.cpp:548-551`). The lease check
  exists only for a standby (`:552-565`).
- A read of an object whose last write is durable answers at once (`seen`, `:595-599`): nothing on the read path
  needs the standby or the witnesses.
- A primary learns that it was replaced only from the standby's term refusal or a witness's `NO term`
  (`tools/snc_server.cpp:1950-1953`, `:1987-1990`). A full partition delivers neither.
- An idle primary does not even notice that its standby is gone: the ack timeout runs only while the standby owes an
  ack (`src/core/replication.cpp:637-643`), and with no writes nothing is owed.

## 3. Reproduction (FACT-RUN)

`experiments/afr_stale_reads/stale_reads.py` uses `tests/test_health.py`'s `Pair(proxied=True)`: node 0 primary,
node 1 sync standby, 2 shards each, durable, three replicated witnesses (`--failover-ms 1000`). Every path to and from
node 0 runs through a proxy (its admin port as the witnesses see it, its replication to node 1, its requests to the
witnesses). Node 0's own client port stays reachable directly: a client on node 0's side of the cut.

1. Create 20 accounts through node 0 and deposit 1 in each (acknowledged).
2. Cut every proxy.
3. Wait until the witnesses choose node 1 and it answers `role=p`.
4. Deposit 1000 in each account on node 1 (acknowledged; balances read back as old + 1000).
5. For 3 s, read every balance on node 0 directly.

Output at `31d144bd` (`experiments/afr_stale_reads/output_31d144bd.txt`):

| Run | Promoted after cut | Reads OK with the old balance | With the new balance | Refused | Node 0 role after |
|---|---|---|---|---|---|
| 1 | 1.13 s | 42,640 | 0 | 0 | `p` |
| 2 | 1.08 s | 42,700 | 0 | 0 | `p` |
| 3 | 1.10 s | 42,680 | 0 | 0 | `p` |

Rerun with revision 2 of the script, which also counts OK answers with any other balance (none in every run).
Revision 0's run gave 42,520 to 42,640 stale reads.

The script exits 1 if the outcome differs from the expectation it is given (`stale` today, `none` once fixed), so the
same script checks the fix.

## 4. Prior art (primary sources)

| System | How the old holder stops | How the new holder waits | Clock assumption | Source |
|---|---|---|---|---|
| Leases (Gray and Cheriton, 1989) | A lease is a term; the holder stops using it when the term ends on its clock | The grantor waits out the term before granting a conflicting lease | "the correct functioning of leases requires only that clocks have a known bounded drift"; a holder clock that runs slow "may continue using a lease which the server regards as having expired" (section 5) | [SOSP 1989](https://courses.cs.duke.edu/spring15/cps210/readings/leases-sosp89.pdf) |
| Chubby | Replicas promise not to elect another master for the master lease, "a few seconds" (2.2) | A new master waits a worst-case lease timeout before operations (4.4) | "the server's clock advance no faster than a known constant factor faster than the client's" (2.8) | [OSDI 2006](https://static.usenix.org/event/osdi06/tech/full_papers/burrows/burrows_html/index.html) |
| PacificA | The primary holds a lease from each secondary | A secondary proposes itself only after a grace period at least the lease | The proof assumes zero drift (recorded in CORE_DECISIONS 7) | [MSR TR 2008-25](https://www.microsoft.com/en-us/research/wp-content/uploads/2008/02/tr-2008-25.pdf) |
| TiKV | The leader records `start` when it sends, and the lease lasts to "`start` + `election timeout` / `clock drift bound`" | Election timeout 10 s, lease 9 s, so "the older leader lease is expired when the next leader is elected" | Monotonic raw clock, because NTP slews the monotonic clock's rate | [TiKV blog](https://tikv.org/blog/lease-read/) |
| Raft thesis, etcd | ReadIndex: a quorum round per read batch. Leases are possible but need a drift bound; etcd's default is the quorum read | n/a for ReadIndex | None for ReadIndex | cited and checked in [AFR_001_CORE_DECISIONS.md](AFR_001_CORE_DECISIONS.md) section 7 |
| LeaseGuard (MongoDB, 2025) | "the log is the lease": a leader's lease is its latest committed entry | A new leader "cannot commit, apply, or acknowledge writes until its latest prior-term entry" is older than the lease; it may accept and replicate writes meanwhile and acknowledge them afterwards | Bounded-uncertainty clocks for inherited reads; a timer variant needs a drift bound ε | [arXiv 2512.15659](https://www.arxiv.org/pdf/2512.15659) |
| Linux clocks | n/a | n/a | `CLOCK_MONOTONIC` "does not count time that the system is suspended"; `CLOCK_BOOTTIME` is "identical to CLOCK_MONOTONIC, except that it also includes any time that the system is suspended" | [clock_gettime(3)](https://man7.org/linux/man-pages/man3/clock_gettime.3.html) |

What SNC takes (INF):
- **The lease starts when the holder sends, and the grant starts when the grantor receives** (TiKV, Gray and
  Cheriton). Each side measures on its own clock; only the rate bound links them.
- **The grantor, not the election, carries the wait** (Chubby, PacificA). SNC's witnesses decide promotion on the
  primary's silence on its admin port, a different path from the replication link (`tools/snc_witness.cpp:1080-1086`).
  A rule of the form "lease shorter than the failover timeout" (TiKV) is not enough here: when only the
  primary-witness path is cut, the standby keeps hearing the primary right up to its promotion. So the promoted node
  waits out its own last grant.
- **A suspend-aware clock for the holder** (`CLOCK_BOOTTIME`), as AFR-G-46 already requires. A suspended holder on
  `CLOCK_MONOTONIC` would see its lease last longer than real time.
- **Not taken:** quorum reads (a round trip per read, against INV 14 and cody's D-01 choice); LeaseGuard's
  log-entry leases (they need a majority log; SNC's pair acknowledges on every member and has no commit index to
  hold back); TrueTime (needs clock hardware SNC does not assume).

## 5. Design (PROPOSED)

### 5.1 Authority, per primary shard

Scope: shards of a **sync primary with witnesses** (`repl_cfg_.sync` and `repl_cfg_.degrade_gate` set). Async
primaries (`--async-replica`), pairs without `--witness` and nodes without replication keep today's behavior: they
have no way to prove authority (async shards never run the degrade logic, `src/core/shard.cpp:2423`; a node without
a standby has no sender), and gating them would make them refuse forever. Their stale-read and two-writer cases stay
with AFR-R-10 and AFR-R-11 (decision PL-6).

In scope, a primary shard answers a client request only while it has **authority**, checked on the shard thread when
the request runs:

- **(A1) a lease:** `lease_now() < lease_until` on this shard's sender (5.2); or
- **(A2) NOT READY on record:** the node's flag `alone_ok` is set (5.4): the witnesses answered OK to a NOT READY or
  DEGRADE request at this node's current term, and the node has asked no READY since.

Since ED-7 (`AFR_EMPTY_PRIMARY.md` 6.1) neither counts until the witnesses have recorded this node primary at its term.

Without authority the shard answers `E_STALE` (an existing status: "no current lease", `include/snc/types.h:39`). It
changes nothing and reveals nothing about the object. An `INDEX` part refused this way answers `E_STALE` where it
answers `E_FENCED` for a withdrawn shard today (`src/core/shard.cpp:1546`).

The check covers every client request a primary shard answers from its state: `run_exec` (reads and mutations, since
a refusal such as insufficient funds also reveals state), creates, deletes and each shard's part of an `INDEX` lookup.
It sits beside the `withdrawn_` check, before the session replay check, as `E_STANDBY` does today: `E_STALE` asks the
client to resend the same request elsewhere, never as new work, so invariant 18 is not touched. Follow-ups from other
shards or nodes are not client requests; they are held instead (5.7).

Why checking when the request starts is enough (INF): authority at time `c` means no new primary has answered
anything before `c` (5.3). The request was sent before `c`, so every write acknowledged before it was sent was
acknowledged by this primary, which applied it. If the shard thread pauses after the check, the answer can only show
this primary's state, and anything it applied but never made durable keeps the answer waiting (R-U7-1, `seen`), which
never completes once the standby is gone. So the answer is the state at `c`.

### 5.2 The lease (wire SNCREPL5)

Mirror of the standby read lease (`src/core/replication.cpp:576-579`, `:930-935`, `:957-965`), the other way round:

L is a constant of the wire version, **1 s**, not a flag. A node that restarts must know the longest grant it may
have given before the restart (5.3); with a flag, a restart with a shorter L would wait too little while the old
primary still held a lease from the longer one (review finding 1). Changing L means a new wire version.

1. **Ping, primary to standby.** Every L/4 the sender sends a frame `RecordsHeader{len 0, kind kFramePing,
   first_lsn = t_send, last_lsn = 0}`. It goes out at the next frame boundary, ahead of queued data and disk
   catch-up, and `t_send = lease_now()` is read when its first byte is written. A ping counts as owed, and any ack
   counts as progress: the ack timeout (`src/core/replication.cpp:637-643`) now runs on an idle link too, so a silent
   standby is noticed without writes.
2. **Grant, on the standby.** When the receiver processes a ping it sets
   `grant_until = max(grant_until, lease_now() + L)` on its own clock, then queues an ack at once with
   `ping_ts = t_send`. `grant_until` lives on the shard, not in the receiver, so it survives `stop_standby` moving the
   receiver into `fence_listener_` and a promotion retried after a throw (`src/core/shard.cpp:2275-2281`,
   `src/core/engine.cpp:1690`; review finding 8).
3. **Lease, on the primary.** On an ack with `ping_ts != 0`, while the link is live:
   `lease_until = max(lease_until, ping_ts + L * 9 / 10)`.
4. `Ack` gains `u64 ping_ts` (24 to 32 bytes); 0 means no ping answered. The magic becomes `SNCREPL5`. A peer of another version is refused at
   the handshake, as the SNCREPL3 and SNCREPL4 changes did: mixed versions fail closed.

Timing (INF, under AFR-G-46 with rate bound ρ): the primary's lease ends at most `0.9L / (1-ρ)` real time after
`t_send`; the grant ends at least `L / (1+ρ)` after the standby received the ping, which is after `t_send`. The lease
ends first when `0.9 (1+ρ) <= 1-ρ`, that is **ρ <= 5.2%**. The existing standby read lease uses the same 0.9 factor,
so one ρ = 5% covers both.

### 5.3 The standby never serves as primary inside a grant

- **Promotion.** `Engine::promote` already stops every receiver first (`stop_standby`, `src/core/engine.cpp:1661`).
  After that no ping is processed, so no grant grows. Promotion then waits until `lease_now() >= max grant_until`
  over all shards, before the new term serves anything (reads, writes, follow-ups, seeds). Writes in that wait are
  not accepted; LeaseGuard's deferred acknowledgement is not needed for a wait of at most L.
- **Start.** Grants are not persisted. A start sets `grant_until = lease_now() + L` before anything else when
  replication is configured (`--replica-of`, `--standby` or `--witness`) **or** the directory may hold a standby's
  records (the existing `after_barrier` test, `src/core/engine.cpp:1170-1176`), whatever flags are given. The second
  half covers an offline promotion started without replication flags (review finding 7). A node that started as a
  primary serves only after that; a standby promoted within L of its start waits the rest. This covers a crash right
  after `PROMOTE` and a reboot (`CLOCK_BOOTTIME` restarts at boot, but real time since any earlier grant is then
  larger).
- Together (INF): a new primary answers nothing before every grant its node gave as a standby has expired, and every
  lease the old primary held ends before the grant it came from. So the old primary's authority (A1) ends before the
  new primary's first answer.

### 5.4 NOT READY on record (A2) is safe without a lease

`alone_ok` is one node-wide flag in `snc_server`'s witness loop:
- **set** when `not_ready()` returns OK (`tools/snc_server.cpp:1853`): the DEGRADE grant (`:1940-1946`) and the NOT
  READY recorded after a start, a promotion, a regression or a seed request (`:1975-1985`);
- **cleared** right before READY is asked, where `not_ready_on_record` is cleared today (`:2009`), and on `withdraw`.
- **term-tagged** (Duet N-1): it holds the term it was granted at and counts only at the node's current term, so a
  missed clear is harmless. It is atomic, written by the witness loop and read by shards; the clear before READY is
  a release store (Duet N-2).

FACT-SNC, the facts the argument needs:
- The witnesses never promote while the group is NOT READY: the watcher skips (`tools/snc_witness.cpp:1085`), and
  the proposal refuses (`:1098`). A promotion itself is chosen NOT READY (`:1101-1104`).
- An OK answer to NOT READY or DEGRADE names this node's term: a request at an older term is answered `NO term`.
- Only READY ends NOT READY, and only the primary asks READY. A delayed READY cannot overtake a later NOT READY
  (causal order, `docs/SYNC_READINESS.md` section 7). Requests in the loop are synchronous, so no OK arrives after
  READY was asked.

So while `alone_ok` is set, the witnesses hold NOT READY for this node's term and no new primary can exist (INF). The
review checked revision 0's shard-level form of this rule and found it sound; this form needs fewer facts.

Why not the shard's degraded state (revision 0): a promoted node starts with no reachable standby, no lease and no
degraded shard. It would reach A2 only after `replica_timeout_ms` (default 2 s), the overdue check and a grant
(`src/core/shard.cpp:2424-2437`), so every failover would refuse reads for about 2 s more (review finding 4). With
`alone_ok`, the promoted node asks its NOT READY right after the promotion (`owe_synced` and `ready_base = 0`,
`tools/snc_server.cpp:1917-1918`) and answers after one witness round. The same holds after a restart.

A2 lets the node answer; it does not let a shard acknowledge writes without its standby. That stays the degrade
gate's job, unchanged.

### 5.5 Clock

A new `lease_now()` reads `CLOCK_BOOTTIME`. Every lease value **and every comparison against one** uses it: the
primary lease and the grants, and the standby read lease, whose comparisons today use `sri_now_ns()` at
`src/core/shard.cpp:560` and `:2430` and the `now_ns` passed into `Sender::poll` and `Receiver::poll`. Mixing the two
clocks would be wrong on a host that ever suspended (review finding 5): `now < lease_until` at `:2430` could stay true
for the whole suspended time, so the primary would never degrade. Other timers stay on `sri_now_ns()`
(`steady_clock`, `src/native/runtime.cpp:38-42`).

### 5.6 Upgrade: a coordinated cutover

A version check proves only that both peers speak the same frames, not that both enforce the rule. So SNCREPL5 means
the whole of section 5: pings and grants, the gate, the promotion wait and the start wait. No build that speaks
SNCREPL5 without all four is ever merged (slice S1, section 10, lands them together). Codex's counterexample to
revision 1 shows why: a primary that gates paired with a standby that grants but does not wait gives the primary up
to 0.9 s of authority while the promoted standby already serves; the reverse pairing leaves an ungated primary.

SNCREPL4 and SNCREPL5 refuse each other, so a pair with one of each does not replicate. A refused handshake does
**not** put the witnesses into NOT READY (Codex, re-review of revision 2): a pair that was READY stays promotable,
because the witness checks READY, STATUS, UUID and term, not the replication version
(`tools/snc_witness.cpp:1085-1104`). An old, ungated primary next to a new standby could then be cut off and keep
answering while the witnesses promote the new standby: the gap this design closes. So a mixed pair must never run,
and the upgrade of a pair is a cutover, not a rolling restart:
1. **Quiesce both old nodes**: disable the supervisor (or anything that restarts a node) for both, stop the
   standby, then the primary; only then replace the binaries. Replacing a binary under a live supervisor can restart
   the stopped standby on the new build while the old primary still runs: a mixed pair (Duet F-3). A fenced old primary is not enough: its
   fence is in memory, and a restart brings back an ungated primary at the old term (AFR-R-12; Duet H-1). The
   standby goes first so the running primary asks DEGRADE and the group is NOT READY: no old-build node can then be
   promoted. Stopping the primary first lets the witnesses promote the old-build standby.
2. Start both nodes on the new build in the usual order.
3. Stopping both quickly can leave READY on record (the primary stopped before DEGRADE was chosen; Codex). So
   if the witnesses decided a promotion in between (the new standby came up first while the old primary was gone
   past `failover_ms`), that is a normal failover between new-build nodes: the promoted node passes the start wait
   (5.3), and the other directory comes back as its standby under the existing role rules (`--rejoin`, N3). The
   cutover then resumes from the witnesses' term and roles, not from the operator's plan.

Tests (S1): a previously READY pair upgraded with a delayed restart of the primary past `failover_ms`: no two nodes
serve at once, and roles recover to match the witnesses' term. A mixed pair is started only to check that its
handshake is refused in both directions; any assertion that no promotion happens is limited to an interval in which
NOT READY is confirmed on record.

A downgrade (SNCREPL5 back to SNCREPL4) is the same cutover, and the old build brings R-09 back.

### 5.7 What does not change

- Witness protocol, witness state, Paxos, placement, the superblock and WAL formats, the client wire.
- Slot moves: the seal rules (MS-1 to MS-4) stay. The D-01 rule "seal and expiry of any older-term source lease" is
  met by 5.3, since a promoted source answers nothing before the old lease ends.
- **Follow-ups are held without authority.** A follow-up runs with `client=false` (`src/core/shard.cpp:3601-3602`).
  Most of its emits wait for the WAL position they depend on, which a cut-off primary never makes durable. One does
  not: for a target this node does not have, `emit_result` routes the fail op at once with `lsn = 0`
  (`:3704-3718`). A group whose link still reaches the old primary would then refund or fail a transfer whose target
  exists on the new primary (review finding 2). So a shard in scope without authority runs no follow-ups: they stay
  queued as during recovery, still counted by their origin, and run when authority returns. If the node is fenced
  instead, its links close and the origin's resume pass re-sends them to the new primary (existing behavior). Whether
  holding them can stall intake for long is checked in S1 (HYP).
- Admin verbs (`AUDIT`, `STATUS`, `HEALTH`) are not client requests and are not gated (section 11).
- The Rust engine has no replication; nothing to change there.

## 6. What it costs

| Cost | Size | Label |
|---|---|---|
| Wire | SNCREPL5: one frame kind, one 8-byte ack field; mixed versions refused | FACT (design) |
| Link traffic | 16 + 32 bytes per shard per L/4 (4 per second) | INF |
| Hot path | One `CLOCK_BOOTTIME` read (vDSO) and one compare per client request | HYP: below noise; measure (M-1) |
| Failover, full partition | One witness round (the promoted node's NOT READY, 5.4). No lease wait when L <= the witnesses' failover time: the standby stopped hearing the primary at the cut, and promotion comes at least `failover_ms` (default 1000) later | INF; measure (M-2) |
| Failover, primary-witness path only | Up to L added: the standby heard the primary until `PROMOTE` | INF; measure (M-2) |
| Restart | Every start of a replicated node waits L (1 s) before serving as primary, then one witness round | FACT (design) |
| Lease lapses on a healthy link | A ping waits at most one frame. A rate-limited catch-up frame from disk takes at most about L/4 at the configured rate (it is cut only between atomic groups, so a larger group takes longer). Other frames are not bounded by time: a link that itself carries less than about 2 MiB/s can still let a lease lapse mid-frame and answer `E_STALE` briefly | FACT-RUN for the paced case (`test_late(SLOW)`); the slow link INF |
| Standby lost while the primary is reachable by the witnesses | Reads stop from lease expiry until the grant (ack timeout + `replica_timeout_ms` + one witness round). Writes already stop for that window | INF; measure (M-2) |
| Idle pair, standby down | The ping makes the ack timeout run on an idle link, so an idle primary degrades and the group goes NOT READY, where today it stays promotable. Safe; an availability change operators will see | INF |

## 7. Trying to break it

Each case was worked against the rules in section 5. Open ones are marked UNRESOLVED.

| # | Case | Outcome |
|---|---|---|
| B1 | Full partition of the primary (section 3) | Lease ends within 0.9L of the last acked ping; refusals `E_STALE`. Closed (INF) |
| B2 | Only the primary-witness path cut; primary and standby still talk | The standby grants until `PROMOTE` arrives, then waits up to L. The primary's lease ends first (5.2). Closed (INF); the regression test must cover this case, it is the one a "lease < failover timeout" rule misses |
| B3 | Only the primary-standby path cut | The primary refuses from lease end until the witness grant, then serves under A2. No promotion is possible (5.4). Closed |
| B3b | Promoted node, standby gone | It answers after its wait and its NOT READY round (A2), not after `replica_timeout_ms`. Closed (review finding 4) |
| B4 | Primary paused (SIGSTOP) past its lease, resumed after the promotion | The check after resume sees the lease expired. Closed. A pause between the check and the answer is covered by 5.1 |
| B5 | Standby restarts while the primary runs; later promoted | Its in-memory grants are lost, but start sets `grant_until = start + L`. Closed |
| B6 | Standby promoted, crashes before its wait ends, restarts as primary | Start wait L. Closed |
| B7 | Old primary restarts while fenced (R-12) | It waits L, then needs acks at its term; the new primary refuses the old term at the handshake (`kRefusedTerm`), so no lease. The witnesses answer `NO term` to its NOT READY. It never serves. Stale-read residue closed (INF) |
| B8 | Shards of one primary disagree (one lease expired, one not) | Each shard answers only for its own objects; the promoted node waits for the latest grant over all shards. Closed |
| B9 | A node restarted with another L while its old grant runs | L is a constant of the wire version (5.2); two versions refuse each other (B10). Closed (review finding 1) |
| B9b | A follow-up reaches the old primary for an object it lacks | Held while it has no authority (5.7). Closed (INF; S1 tests it) |
| B9c | Offline promotion without replication flags | The start wait applies on `after_barrier` too (5.3). Closed (review finding 7) |
| B10 | Mixed binaries during an upgrade | SNCREPL4 and SNCREPL5 refuse each other, and SNCREPL5 exists only with the whole protocol (5.6), so no build grants without waiting or gates without granting. A refused handshake does not stop a promotion of a READY pair, so a mixed pair never runs: both old nodes are quiesced first, and a promotion decided during the cutover is a normal failover between new-build nodes. Closed by procedure (Codex, revisions 1 and 2); the procedure is an operator rule, not enforced by the nodes |
| B11 | A clock runs faster or slower than 5% | Outside AFR-G-46; two authorities can overlap undetected. UNRESOLVED by design (stated assumption) |
| B12 | VM pause that hides time from the guest, or live migration | Outside AFR-G-46 (as D-01 states). UNRESOLVED by design |
| B13 | Operator or forged `PROMOTE` while the primary is healthy (R-13) | Reads stay safe (the standby waits its grant). Writes: the old primary's sender is refused at the new term and withdraws, but it may first ask the witnesses for a NOT READY, and they grant it because they never promoted. Two writers for that window. UNRESOLVED here; the fix is R-13's term guard |
| B14 | Pair without witnesses (R-11), operator promotes the standby | Out of scope (5.1): unchanged, stale reads and two writers remain. UNRESOLVED here (R-11, PL-6) |
| B15 | Async pair (R-10) | Out of scope (5.1): unchanged. Gating it would make an async primary refuse whenever its standby is gone, since it never asks for a grant. UNRESOLVED here (R-10, PL-6) |
| B16 | Witness state restored or rolled back (R-19) | A restored witness can forget a NOT READY and promote while `alone_ok` holds. Outside the contract today (`docs/PAXOS_BALLOTS.md` section 9). UNRESOLVED |
| B17 | Old primary still reports `role=p` (R-14) | Unchanged: status is not gated. A witness ignores a `role=p` at an old term (`tools/snc_witness.cpp:1049`). Not a safety issue; listed in section 11 |

## 8. Measurements and experiments (planned, none run)

- **M-1, hot path.** `snc_bench` reads and deposits, 2 shards, durable, gate on and off, interleaved, dev VM. Expect
  within noise (HYP).
- **M-2, timing.** In the test of slice S1: failover time for B1 and B2, and the read gap for B3, against main.
- **R640.** Not needed to decide anything here. None proposed.

## 9. Decisions for cody (one recommendation each)

| # | Decision | Recommendation |
|---|---|---|
| PL-1 | Adopt the primary lease of section 5 for sync pairs with witnesses: a primary shard answers a client and runs follow-ups only under a lease from its standby or with NOT READY on record at its term; a promoted or started node waits out its grants first | **Yes.** It is cody's D-01 lease in its smallest form for the current pair, and it closes the only open wrong-answer gap of the reference configuration |
| PL-2 | Replication wire SNCREPL5: a ping frame and an 8-byte ack field; mixed versions refused; SNCREPL5 exists only with the whole protocol, and an upgrade is a cutover that quiesces both old nodes first (5.6) | **Yes.** No smaller change gives the primary a send time the standby has seen (5.2) |
| PL-3 | Lease length L = 1 s, a constant of the wire version, ping every L/4; no flag | **Yes.** A flag lets a restart wait less than an old grant (review finding 1). At the witnesses' default `--failover-ms 1000` a full partition adds no lease wait |
| PL-4 | A primary without authority answers `E_STALE`, and `net::Client` fails over on it like `E_STANDBY` | **Yes.** An existing status with the right meaning; no client wire change |
| PL-5 | Lease clock `CLOCK_BOOTTIME` for both leases and every comparison; rate bound ρ = 5% stated in the configuration contract (AFR-G-46); grants never persisted, a replicated start waits L | **Yes.** It is what AFR-G-46 already requires, 5% matches the 0.9 factor already in use, and one second at start replaces a write on every grant |
| PL-6 | AFR-R-10 and AFR-R-11 stay out of this design and get their own small slice: refuse automatic promotion of an async standby, and refuse a sync pair without witnesses unless a flag accepts it | **Yes, as a separate slice after this one.** Both lose acknowledged writes, but only outside the reference configuration, and both fixes are start-up refusals |

## 10. Build slices (proposed, none started)

Each slice: one PR, Codex and Duet approve the exact head, cody's merge tap. Comments only where the why is not
obvious.

1. **S1, the protocol, in one PR** (Codex: a version must name the complete gate and waits). Built as reviewable
   commits on one branch, merged once:
   - `lease_now()` and every lease comparison moved to it (5.5); SNCREPL5 ping and ack; pings ahead of data; the
     sender's `lease_until` and the shard's `grant_until`; ping counts as owed and any ack as progress; gauges
     `lease_ms_left`, `grant_ms_left`.
   - `alone_ok` (5.4); the authority check (5.1) on every client path; follow-ups held without authority (5.7); the
     promotion wait and the start wait (5.3); `net::Client` on `E_STALE`.
   - Tests in `test_replication`: the lease renews on an idle link and during disk catch-up, expires within 0.9L of a
     cut, the grant outlasts it; an idle cut standby is noticed by the ack timeout; an SNCREPL4 peer is refused in
     both directions (old primary with new standby, new primary with old standby). The cutover test of 5.6: a
     previously READY pair, primary restarted past `failover_ms`, no overlapping service, roles recovered; a
     no-promotion assertion only while NOT READY is confirmed on record.
   - `experiments/afr_stale_reads/stale_reads.py 3 none` passes; it cannot test B2 or the promotion wait (the lease
     has run out before the promotion), so the ctest below is required (Duet N-3). A ctest regression covers B1, B2 and B3. B2 checks
     admission order, not reply arrival (a request admitted under a valid lease may legally answer late, 5.1): after
     the promoted node acknowledges a write, a **new** read sent to the old primary must not answer OK with the old
     value. B2 also runs a promotion just after a grant (a ping answered right before `PROMOTE`).
   - Also: a promoted node answers within one witness round (B3b); a follow-up fail op is not sent by a cut-off
     primary (B9b); async and no-witness pairs answer as today.
   - Negative mutations, each must fail a test: gate removed (B1 stale), promotion wait removed (B2 overlap),
     `alone_ok` never set (B3 never serves after the grant), `alone_ok` not cleared before READY (a test that
     promotes after READY with the old primary still answering), start wait removed (B6), follow-up hold removed
     (B9b), ack field ignored (no lease, reads refused).
2. **S2, records.** Register rows AFR-R-09, R-12, G-28, G-33 and G-46; `docs/CORE_CONTRACTS.md` section 5;
   `docs/REPLICATION.md` (with the cutover rule of 5.6); STATUS.

M-1 and M-2 run inside S1.

## 11. Unresolved

- Clock-rate drift beyond ρ and pauses that hide time (B11, B12): stated assumptions, not detected. AFR-G-46 says an
  implementation SHOULD fence itself on inconsistent peer clocks; no detector is proposed here.
- Two writers through an unguarded `PROMOTE` (B13, AFR-R-13) or without witnesses (B14, AFR-R-11).
- Async pairs (B15, AFR-R-10).
- Restored witness state (B16, AFR-R-19).
- Status: the old primary still reports `role=p` (AFR-R-14, AFR-G-34). A smaller follow-up could add an
  `authority=0|1` field to `HEALTH` without changing `role`.
- The upgrade cutover (5.6) is an operator rule. Nothing stops an operator from running an old-build node beside a
  new one; the handshake refusal only keeps them from replicating.
- Admin verbs that read object state (`AUDIT`) are not gated. They are operator tools, not client reads.
- Whether a client request forwarded from another group reaches the owner's `run_exec` with `client=true` (shard-local
  forwarding does, `src/core/shard.cpp:234`, `:489`). S1 must check it; if not, the gate must cover that path too.
- Whether holding follow-ups on a shard without authority can stall intake on other shards for long (5.7, HYP).

## 12. Review record

Revision 0 was given to an independent Opus reviewer told to break it, with the code at `31d144bd` (read only). It
confirmed three parts: A2 in its shard form (single process), no grants after `stop_standby` (`Receiver::fence`,
`src/core/replication.cpp:747-751`, `:787-788`), and the ρ <= 5.26% arithmetic. Its findings and what revision 1 does:

| # | Severity | Finding | Revision 1 |
|---|---|---|---|
| 1 | high | A restart with a shorter L waits less than an old grant: two primaries | L is a constant of the wire version (5.2, PL-3) |
| 2 | high | Follow-ups are not gated; the fail op for a missing target goes out at once (`lsn = 0`), so an old primary can refund a transfer whose target exists on the new primary | Follow-ups held without authority (5.7) |
| 3 | high | Gating async, no-witness and unreplicated nodes makes them refuse forever | Scope: sync pairs with witnesses only (5.1) |
| 4 | medium | Every failover would refuse reads for about `replica_timeout_ms` more | A2 from the NOT READY answer (5.4) |
| 5 | medium | Lease comparisons use `sri_now_ns()`; moving only the values mixes clocks | Every comparison moves to `lease_now()` (5.5) |
| 6 | medium | Pings queued behind catch-up or data can let a healthy lease lapse; ack timeout loops | Pings ahead of data, `t_send` read at write, any ack is progress (5.2); a residual stays HYP (section 6) |
| 7 | low-medium | Offline promotion without replication flags skips the start wait | Start wait also on `after_barrier` (5.3) |
| 8 | low | A promotion retried after a throw finds no receiver and loses the grant | `grant_until` on the shard (5.2) |

Codex reviewed revision 1 at `14483cbf` (PR #605 comment 8001267292): **HOLD**, one blocking gap, two test
clarifications. It found the fresh NOTREADY version and the READY base check support A2 under the stated witness
assumptions (static design and source review; it did not rerun the experiment).

| Codex item | Revision 2 |
|---|---|
| Revision 1's S1 sends grants under SNCREPL5 but its S2 adds the waits; mixed builds handshake, and a ping right before `PROMOTE` gives the gating primary up to 0.9 s of authority while the S1 standby serves at once; the reverse leaves an ungated primary | SNCREPL5 names only the complete protocol; lease, gate and both waits land as one slice (section 10); coordinated cutover with the old primary stopped or fenced first (5.6); both mixed directions and a promotion just after a grant are tested |
| B2 should check admission order: a request admitted before expiry may finish late, so comparing reply arrival times can reject a legal reply | B2 sends a new read after the promoted node acknowledged a write (section 10) |
| `stale_reads.py` passes `none` with a third, unexpected balance | Any OK answer with neither the old nor the new balance fails the run; `none` also needs zero such answers |

Codex re-reviewed revision 2 at `121f30f3` (comment 8001687302): **HOLD**. The split-build blocker is closed, and
it checked all eight combinations of the script's verdict logic. One correction: a refused handshake does not put
the witnesses into NOT READY, so a READY pair whose old primary is stopped can be promoted before a replacement asks
NOT READY, and revision 2's blanket "never promoted" test would reject a legal failover. Revision 3: the cutover
quiesces both old nodes and resumes from the witnesses' term and roles; the test uses a previously READY pair with a
delayed restart, checks no overlapping service and role recovery, and asserts no promotion only while NOT READY is
confirmed (5.6, section 10, B10).

Duet APPROVE at `121f30f3` with nonblocking notes N-1 to N-3; rev 3 folds them into 5.4 and S1.

The first reviewer's unresolved items are in section 11 (forwarded requests from another group) and 5.1 (`INDEX` status). It found no
issue with several groups on one witness set.
