# U-7: durable semantics of state-dependent refusals

Status: **PROPOSED** (evidence and specification only). No engine behaviour changed; no accepted or frozen contract
text changed. The C++ engine stays pinned for B1. Labels follow `docs/ENGINEERING_PRINCIPLES.md`: **FACT** (ran it or
read it in this repository), **EXT** (external primary source, cited), **INF** (inferred), **HYP** (untested).

Trigger: Codex's independent review relayed by cody on 2026-12-11, section 3 (U-7), steps 1-5. Background: U-7 in
`rust/README.md`; OD-2 and X-3 in the Rust/C++ comparison plan (PR #256, not merged).

## 0. Disposition

| Field | Content |
| --- | --- |
| Severity | **MEDIUM-HIGH** correctness gap in the client contract. Nothing acknowledged as OK is lost and no state is corrupted, but a client can receive a definite refusal (insufficient funds, version conflict, not empty) that no durable history explains, and act on it (cancel an order, retry with a new version that later conflicts again). |
| Verified facts | C++: reproduced over the wire, 3/3 (section 2). Rust `Shard` API: reproduced, deterministic. Rust `snc_rs_server`: not observable, 3/3, only because its lock-step loop commits before answering. Both engines set no durability wait on any refusal except `E_NOT_FOUND` of a tombstone (section 3). The spec and CORE_CONTRACTS say nothing about a refusal's durability (section 1). |
| Inference | The window in C++ is one group commit (50 us timer plus device write latency) and exists whenever a refusal follows an undurable write to the same object; Rust Stage B (pipelined commit) would open it in the Rust server too. Follow-ups run with `allow_undurable`, so a follow-up's `E_NOT_FOUND` on an undurable tombstone feeds a durable refund (section 8, A-1; not reproduced). |
| Required action | Rule on the contract in section 5 (R-U7-1..R-U7-5). Then: Rust implements it in its own authorized slice with the tests of section 7; C++ follows only after B1 closes; until then the difference is recorded as X-3 and the differential test stops pinning Rust to C++ on refusals. |
| Owner / lane | Contract: cody (decision), Codex (review of the text). Rust implementation: the Rust lane, as a separate authorized slice. C++: after B1, separately authorized. |
| Verification | Section 7: the crash repro must turn from violation to no violation on each engine once implemented; a negative mutation (wait removed) must fail it; latency of refusals reported as exploratory until a counted campaign. Three-way review per the review's section 6. |
| Dependencies | ObjectID non-reuse (sibling thread: residual lease gap) for "absent = durably absent"; AFR-R-33 for "the WAL prefix is the history"; the cut-off-primary stale-read gap (CORE_CONTRACTS section 5, R-2) applies to refusals exactly as to reads and is not closed by this. |
| Decision for cody | **Accept R-U7-1..R-U7-5 as the contract direction** (recommended): a reply that depends on object state is released only once every write it observed is durable at the request's durability class; `allow_undurable` or `Durability::APPLIED` opts out; stateless and availability errors return at once. Rust implements it first; C++ after B1. |

What was run versus read:

- **Ran:** `experiments/u7_refusal_durability/repro.py` against `snc_server` (C++, built at 0948576, Release) and
  `snc_rs_server` (3 runs each), and `rust/examples/u7_refusal.rs` (output in `experiments/u7_refusal_durability/`).
- **Read:** `src/core/shard.cpp`, `src/types/account.cpp`, `src/net/server.cpp`, `src/core/engine.cpp`,
  `rust/src/shard.rs`, `rust/src/account.rs`, `rust/src/bin/snc_rs_server.rs`, `docs/CORE_CONTRACTS.md` sections 3-6,
  `rust/README.md`, the comparison plan on PR #256's branch. External sources in section 4.
- **Not done:** latency measurement of the proposed rule (section 6 is reasoning), replication-mode repro, any
  multi-shard or follow-up repro.

## 1. The gap

FACT. A mutation in both engines runs in shard order: lookup, checks, `validate` (which reads the payload), then
`apply` and a WAL append. A later operation on the same shard sees the applied state at once (CORE_CONTRACTS section 3,
stage APPLIED). Success replies and default reads wait for the object's last LSN to be `durable()` (in C++ that
includes the standby's ack in sync mode, `shard.h:556-560`). Refusals do not wait: `run_exec` returns them with
`wait_lsn = 0` (`shard.cpp:581-622`), and Rust's `reply(..., 0)` does the same (`rust/src/shard.rs:300-320`).

So: balance 100 durable; `withdraw 100` applied and logged, not yet durable; `withdraw 50` is refused
`INSUFFICIENT_FUNDS` and the refusal is sent; a crash loses the first withdraw (it was never acknowledged, so losing
it is allowed). The client now holds a refusal that the recovered state (balance 100) contradicts.

FACT. Nothing in the repository specifies this. CORE_CONTRACTS section 3 says only that "a refusal before
[ACCEPTED] changes nothing"; R-1 and R-2 (section 5) cover `OK` reads; the durability classes (section 4) cover
mutations. The spec's execution sequence completes a refusal with "nothing changed" (`rust/README.md` U-7).

INF. A refusal is a read: it reports a property of the state it observed. Under linearizability (EXT: Herlihy and
Wing, "Linearizability: A Correctness Condition for Concurrent Objects", TOPLAS 1990) every completed operation,
including one that returns a failure value, must take effect at a point consistent with the object's history. If
the history that survives the crash is the durable prefix, a refusal that observed a non-durable write has no
linearization point in it.

## 2. Reproduction (step 1)

FACT (ran). Details and raw output: `experiments/u7_refusal_durability/README.md`, `output.txt`.

| Target | Withdraw 50 | Deposit, expected v1 | Default read (control) | Recovered | Verdict |
| --- | --- | --- | --- | --- | --- |
| C++ `snc_server` | `E_APP INSUFFICIENT_FUNDS`, at once | `E_VERSION_CONFLICT` v2, at once | withheld | balance 100, v1 | violation 3/3 |
| Rust `snc_rs_server` | withheld | withheld | withheld | balance 100, v1 | none 3/3 |
| Rust `Shard` API | released (`ready` = Ok) | released, v2 | pending | balance 100, v1 | violation |

The crash point is a frozen filesystem's image (every completed write durable, the withdraw not), so the C++ result
is deterministic. The Rust server masks the rule: its loop executes a batch, commits, then answers
(`snc_rs_server.rs:121-146`), and the commit blocks, so the probes never ran. That is D-8 (lock step), which Stage B
plans to remove.

## 3. Classification of every reply (step 2)

"Client" means a reply a client receives. Line numbers at 0948576. Four classes:

- **S, state-dependent:** the verdict depends on an object's current state (value, version, existence, type, size).
- **R, request-only:** the verdict depends on the request (and the static type/op registry) alone; every state of
  the object would give the same verdict or `E_NOT_FOUND`.
- **A, availability / routing / resource:** says where or when to retry; makes no claim about object state.
- **D, already durability-gated.**

### 3.1 C++

| Reply | Site | Class | Waits today |
| --- | --- | --- | --- |
| wire: bad kind, bad INDEX body, sequenced INDEX | `server.cpp:114`, `:161` | R | no |
| `E_SHUTTING_DOWN` | `engine.cpp:1716-1781` | A | no |
| `E_OVERLOADED` (follow-up backlog, admission R1, waiter budget, exchange X, pending budget, forwarded) | `shard.cpp:216, 288-292, 350, 440, 647, 1511, 1551, 1592, 1720`; `engine.cpp:1688` | A | no |
| `E_NO_MEMORY` (create alloc, `reserve`, external args) | `shard.cpp:746, 1407, 1501, 1704, 2839` | A | no |
| `E_STANDBY`, `E_STALE` | `shard.cpp:135, 543-557, 1314` | A | no |
| `E_MOVED`, `E_MIGRATING`, `E_NOT_OWNER` | `shard.cpp:144, 165, 225, 385` | A | no |
| `E_FENCED` (waiters at fencing) | `shard.cpp:2164-2169` | A (in doubt, by definition) | n/a |
| replayed outcome, `E_REPLAYED_OLD` | `shard.cpp:1190-1203` | D (session record) | **yes** |
| `E_NOT_FOUND`, tombstone | `shard.cpp:574-576`, `795-796` | S | **yes**, unless `allow_undurable` |
| `E_NOT_FOUND`, absent | same | S, durably stable (tombstones are erased only once the delete is durable) **given no ObjectID reuse** | not needed |
| create: `E_TYPE_MISMATCH` unknown type, `E_BAD_ARGS` args length | `shard.cpp:724, 729` | R | no |
| create: `validate` rejections (`E_BAD_ARGS` layout/lengths, `E_APP OVERFLOW` negative balance) | `account.cpp:40-43` (runs on a zeroed new object) | R | no |
| exec: `E_UNKNOWN_OP`, client calling a follow-up op, `max_args` | `shard.cpp:581, 591, 606` | R (but answered only for an existing object, see 8, A-2) | no |
| exec: `E_TYPE_MISMATCH` | `shard.cpp:585` | S (object's type and existence) | no |
| exec/delete: `E_VERSION_CONFLICT` (carries the current version) | `shard.cpp:611, 801` | S | **no** |
| `validate` arg checks: wrong length, amount <= 0, email length, transfer to self or null | `account.cpp:60, 70-72, 89-91, 107-109, 221-223` | R | no |
| `E_APP INSUFFICIENT_FUNDS` (withdraw, transfer) | `account.cpp:92, 225` | S | **no** |
| `E_APP OVERFLOW` (deposit; transfer reading the local peer) | `account.cpp:74, 228` | S (transfer: the **peer's** state too) | **no** |
| `E_APP BUSY` (transfer, outbox full) | `account.cpp:232` | S (also depends on whether `local(to)` found the peer) | **no** |
| `E_APP NOT_EMPTY` (delete) | `account.cpp:133` | S | **no** |
| `E_TOO_LARGE` from `reserve` (object length + entry > max size) | `shard.cpp:2836` | S | **no** |
| `E_UNKNOWN_OP` from System types' `refuse` | `session.cpp:10`, `slot_state.cpp:10` | R | no |
| index lookup results | `shard.cpp:1310-1420` | read; hides non-durable states already (CORE_CONTRACTS 5, R-5) | n/a |

Not client replies: the migration verbs' statuses (`shard.cpp:3924-4268`, admin protocol between nodes) and
`net/client.cpp`, `net/cluster_client.cpp` (client-side). Follow-up results: section 8, A-1.

### 3.2 Rust

| Reply | Site | Class | Waits today |
| --- | --- | --- | --- |
| wire: sequenced flag, unknown kind | `snc_rs_server.rs:182, 195` | R | no (but sent after the batch commit) |
| `E_NOT_FOUND`, tombstone / absent | `shard.rs:262-268` | S (absent stable given no ID reuse) | tombstone yes |
| create: `TypeMismatch`, `BadArgs` length, `validate` rejections | `shard.rs:283, 288, 292`; `account.rs:110-118` | R | no |
| exec: `UnknownOp`, `BadArgs` length | `shard.rs:307, 313` | R (existing object only) | no |
| exec: `TypeMismatch` | `shard.rs:310` | S | no |
| exec/delete: `VersionConflict` | `shard.rs:316, 349` | S | **no** |
| `validate` arg checks (`exact`, amount <= 0, email length) | `account.rs:102-105, 143-146, 155-158, 183` | R | no |
| `App INSUFFICIENT_FUNDS`, `App OVERFLOW` (deposit), `App NOT_EMPTY` | `account.rs:148, 160, 197` via `shard.rs:319, 355` | S | **no** |

Rust has no admission, replication, routing, sessions, index or transfers, so it has no class A or D replies.

## 4. Prior art (primary sources)

- EXT, FoundationDB: transaction logs "only respond to the proxy once the data has been written and fsync'ed", and a
  client's read version is "the maximum commit version", because "it is not safe to do reads at the largest version
  the master has provided". Conflicts are judged against committed writes. So every read, and every conflict
  verdict, is against durable state. ([Technical overview](https://github.com/apple/foundationdb/wiki/Technical-Overview-of-the-Database),
  [architecture](https://apple.github.io/foundationdb/kv-architecture.html))
- EXT, TigerBeetle (closest workload: accounts, transfers that fail with per-event codes): "Each request receives one
  reply", "The cluster commits an entire request at once", events in a committed batch "succeed or fail
  independently", and "Once committed, an event will always be committed". The primary replies only after a
  replication quorum has written the prepare to its WAL and it is committed. A failed transfer's result is therefore
  produced by executing a durable, replicated log. ([requests](https://docs.tigerbeetle.com/coding/requests/),
  [VSR](https://docs.tigerbeetle.com/about/internals/vsr))
- EXT, Calvin (Thomson et al., SIGMOD 2012, [paper](https://www.cs.princeton.edu/courses/archive/fall19/cos418/papers/calvin.pdf)):
  transaction inputs are sequenced and replicated before execution, so logic-induced aborts are deterministic
  functions of a durable input log and survive any replica failure. (INF from the paper's design; not quoted.)
- EXT, PostgreSQL as a counter-example of the gap's shape: with synchronous replication a commit is marked visible to
  other sessions before the standby confirms; Bruce Momjian (pgsql-admin, 2024-01-12) lists "Flush the write-ahead
  log to durable storage" before "Mark the commit as visible to other sessions", and notes visibility on the primary
  before the replica. Locally, PostgreSQL flushes before visibility, so a constraint error never depends on an
  unflushed local commit, but in sync replication it can depend on one the standby lacks.
  ([thread](https://www.postgresql.org/message-id/ZaHArQHT6dRnDm4A@momjian.us))
- EXT, Redis as the weak end: replies come from memory; with `appendfsync everysec` acknowledged writes can be lost
  ([persistence](https://redis.io/docs/latest/operate/oss_and_stack/management/persistence/)). Errors are answered the
  same way.

INF. Systems that promise durable acknowledgements answer every state-derived reply, refusals included, from state
that is already durable (FoundationDB by reading at a durable version, TigerBeetle and Calvin by executing a durable
log). SNC executes before logging (like PostgreSQL), so it gets the same property the way SNC already does for reads:
by holding the reply until the observed writes are durable. Nothing is copied from these systems; the mechanism is
SNC's existing waiter.

## 5. Proposed contract text (step 3) — PROPOSED

To be added to CORE_CONTRACTS beside R-1..R-5 once ruled; numbering is provisional.

- **R-U7-1 (durable refusals).** A reply of class S (section 3) to a request in the default mode is released only
  when every write it observed is durable at the class the mode acknowledges at (LOCAL_DURABLE, or HA_DURABLE in sync
  mode; the same `durable()` point as a default read). "Observed" means every object the decision read, including a
  tombstone and including a `local()` peer, and its last LSN at that moment. An implementation may over-approximate
  with the shard's last logged LSN.
- **R-U7-2 (linearization).** A refusal takes effect at its execution point in its owner shard's order, like a read.
  With R-U7-1, the history that survives any covered crash contains every write the refusal observed, so the refusal
  has a valid linearization point in it; later writes that the crash loses were not acknowledged and are not part of
  any acknowledged history.
- **R-U7-3 (opt-out).** A request with `allow_undurable`, or a mutation with `Durability::APPLIED`, may get a class S
  reply at once. Its `durable` flag is then false unless the observed writes happened to be durable. Rationale: such a
  request already accepts an answer a crash can contradict; making its refusal slower than its success would be odd.
- **R-U7-4 (immediate replies).** Class R and class A replies are released at once and assert nothing about the
  object's state or existence. Class D keeps its existing gates.
- **R-U7-5 (reply flag).** A class S reply released under R-U7-1 carries `durable = 1`, the same meaning the flag has
  for reads ("the state this reply reports is durable").

Consequences, all INF:

- A waiting refusal uses a waiter and is subject to admission like a waiting read: under waiter pressure it becomes
  `E_OVERLOADED` (class A). That is safe to resend: a refused mutation changed nothing, so invariant 18 is not
  involved.
- A waiting refusal on a primary that is fenced becomes `E_FENCED` (in doubt). A resend is safe for the same reason.
- `E_NOT_FOUND` for an absent object stays immediate; its correctness rests on ObjectIDs never being reused
  (dependency on the lease thread).

## 6. Latency and batching (step 4)

All INF from the commit paths; nothing measured.

- **When it costs anything:** only when an observed object has a write in flight (last LSN above the durable LSN).
  A refusal on a quiet object is answered exactly as now.
- **What it costs then:** the wait for the group commit that is already scheduled for that write. No new WAL bytes
  and no extra flush or fsync: refusals log nothing. In C++ that is at most the 50 us timer plus one device write
  (`snc.h:372`, `storage.cpp:645`), the same as the write it follows and the same as a default read of that object
  today. In sync mode it adds the standby's ack, as for reads.
- **Shard throughput:** unchanged in C++ (the reply is deferred as a waiter, `complete_local`, `shard.cpp:461-474`;
  the shard keeps executing). Memory: one waiter (256 bytes plus result; refusals have no result) per waiting refusal,
  counted in the existing waiter budget.
- **Rust today:** zero visible change in `snc_rs_server`, which already answers after the batch commit. In the
  library it is setting `wait_lsn` to the object's last LSN instead of 0 in `reply`/`rejected`/`VersionConflict`;
  the `Pending` type already enforces the rest. Rust ops read only their target, so the object's last LSN is exact.
- **C++ (after B1):** `run_exec`, `run_delete` set `wait_lsn` on class S refusals, and `OpCtx::local` must also report
  the last LSN of a peer it looked up, including a tombstone, which today it does not track for `validate`.
- **Workloads that notice it:** refusal-heavy hot keys (insufficient-funds bursts, optimistic-concurrency retry loops).
  Their refusal latency rises from memory speed to commit latency. HYP: this also damps conflict-retry spinning on
  versions that are not yet durable. B1/B2 workloads: refusal rates are not reported separately in the frozen
  criteria; X-3 already excludes refusal-dependent cells from counted Rust/C++ runs until both engines implement the
  ruling.
- **Measurement to do (exploratory first):** refusal latency p50/p99 and ops/s with a refusal-heavy hot-key mix, with
  and without the rule, on the Rust library loop and later on C++.

## 7. Test plan (step 5)

For each engine, run only after it implements the ruled contract (Rust in its slice; C++ after B1):

1. **Crash repro (wire):** `repro.py` must report no violation, with P1/P2 withheld until the crash, P3 control still
   withheld, P4 still answered. Run 20 times.
2. **Library test (Rust):** `u7_refusal.rs` turned into a test: P1 and P2 `ready` must be `Err(Pending)` until
   `commit`, then `durable = true`.
3. **Opt-out:** with `allow_undurable`, and separately with `Durability::APPLIED`, P1/P2 return at once with
   `durable = false`.
4. **Quiet object:** a refusal on an object whose last write is durable returns at once (no regression in latency).
5. **Class R/A stay immediate:** malformed args, unknown op, overload: answered while the freeze holds.
6. **Peer (C++):** a same-shard transfer refused `OVERFLOW` because of the peer's undurable state waits for the
   peer's LSN; same for `BUSY` with an undurable tombstone as `to`.
7. **Replication (C++):** in sync mode, a refusal after an undurable write waits for the standby's ack (repro with the
   standby's filesystem frozen).
8. **Negative mutations:** remove the wait on (a) version conflict, (b) validate rejections, (c) the peer LSN: tests
   1, 2 and 6 must fail.
9. **Differential:** compare refusal statuses and the `durable` flag under the ruled contract; during the gap the
   C++ side is expected to differ (X-3), and the test must not pin Rust to it.
10. **dm-log-writes power-loss runs** (existing `rust/durability/rs.py` judge): extend the checker so a refusal
    acknowledged before a mark is judged against the replayed image.

## 8. Adjacent findings (not U-7's contract; reported)

- **A-1, follow-ups decide on undurable state (INF from code, not reproduced).** `run_emit` runs follow-ups with
  `allow_undurable = true` (`shard.cpp:3413-3416`). A credit to an account whose delete is applied but not durable
  gets `E_NOT_FOUND` and routes the fail op (refund) at once (`shard.cpp:3526-3535`). If a crash loses the delete, the
  account exists, the source has a durable refund, and the transfer reads as refused against an account that was
  never deleted. Money is conserved. Owner: transfers/follow-up contract; needs its own ruling.
- **A-2, request errors reveal existence.** `E_UNKNOWN_OP` and `E_BAD_ARGS` are checked after the lookup, so they are
  answered only for an object that exists in memory, possibly with an undurable create. R-U7-4 says they assert
  nothing about the object; the simpler alternative (wait on every reply after a successful lookup) costs only
  erroneous requests and is equally acceptable.
- **A-3, cut-off primary.** A primary cut off before it learns of a newer term can refuse from state the new primary
  has overwritten, exactly as it can serve stale reads (CORE_CONTRACTS 5). R-U7-1 does not close that.

## 9. Unresolved

- No measurement of the rule's cost (section 6 is reasoning).
- Repro covers one shard, no replication, no follow-ups; A-1 is not reproduced.
- "Absent means durably absent" was checked for tombstone erasure only; slot moves and shard-count remap were not
  analyzed for it (they refuse before the lookup while a slot is sealed or staged).
- Whether `Durability::APPLIED` should opt out (R-U7-3) is a judgment call; the alternative is `allow_undurable` only.
