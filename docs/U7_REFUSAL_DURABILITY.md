# U-7: durable semantics of state-dependent replies

Status: **PROPOSED** (evidence and specification only), **revision 3**. No engine behaviour changed; no accepted or
frozen contract text changed. The C++ engine stays pinned for B1. Labels follow `docs/ENGINEERING_PRINCIPLES.md`:
**FACT** (ran it or read it in this repository), **EXT** (external primary source, cited), **INF** (inferred),
**HYP** (untested).

Trigger: Codex's independent review relayed by cody on 2026-12-11, section 3 (U-7), steps 1-5. Background: U-7 in
`rust/README.md`; OD-2 and X-3 in the Rust/C++ comparison plan (PR #256, not merged).

Revision 2 answers Codex's re-review of PR #258 (HOLD, finding U7-A: request errors reached only after a successful
lookup reveal existence). Replies are now classified by **code path, not by status**: everything produced after the
owner consults object state is an outcome that waits; only replies produced before that are request-only. The one
exception, non-outcome statuses (overload, no memory, fenced), is narrowed and justified in section 5 and must carry
no object data. Two new repros show the leak (existence) and the exception's present defect (overload carries an
undurable version).

Revision 3 answers Codex's final-head re-review (HOLD, U7-B and U7-C):

- **U7-B.** Revision 2 put `E_FENCED` beside overload and justified resending all of them because "a refused mutation
  changed nothing". That is wrong for `E_FENCED`, whose outcome is unknown. Replies are now split by what the client
  knows: definite non-execution, applied, or unknown; unknown is resolved only through the session (same sequence)
  or by reconciliation, never by an unsequenced resend (R-U7-7).
- **U7-C.** Revision 2 claimed a post-lookup non-outcome carrying no data reveals nothing. It does: the new overload
  probes show that, under the same pressure, the status alone tells a present ID from an absent one and tells whether
  `validate` passed on undurable state. Revision 3 removes most of it with a mechanism (admission before the lookup,
  M-U7, an amendment to S1's R1 placement) and turns every other post-lookup reply into one that waits. Exactly two
  post-lookup replies stay immediate; what each reveals is named and bounded as a permission (P-U7-1, P-U7-2), and
  timing is stated as outside the contract (P-U7-3).

## 0. Disposition

| Field | Content |
| --- | --- |
| Severity | **MEDIUM-HIGH** correctness gap in the client contract. Nothing acknowledged as OK is lost and no state is corrupted, but a client can receive a definite answer (insufficient funds, version conflict, bad arguments for an object that then never existed) that no durable history explains, and act on it. |
| Verified facts | C++ over the wire, 3 scenarios, each a violation (section 2): state refusals; request errors for an object whose create the crash loses; under overload, `E_OVERLOADED` carrying an undurable version and its status alone distinguishing present from absent and validation passed from failed. Rust `Shard` API: the first two, deterministic. Rust `snc_rs_server`: none observable, only because its lock-step loop commits before answering. Spec and CORE_CONTRACTS are silent on a refusal's durability (section 1). |
| Inference | The window in C++ is one group commit (50 us timer plus device write latency); Rust Stage B would open it in the Rust server. A-1 (follow-ups decide on undurable tombstones) is inferred, not reproduced. |
| Required action | Rule on R-U7-1..R-U7-7, the mechanism M-U7 and the permissions P-U7-1..P-U7-3 (section 5). Then Rust implements it in its own authorized slice with the tests of section 7; C++ only after B1 closes, tracked as X-3 until then; the differential test stops pinning Rust to C++ on these replies. |
| Owner / lane | Contract: cody (decision), Codex (review of the text). Rust: the Rust lane, separate authorized slice. C++: after B1, separately authorized. |
| Verification | Section 7: each repro scenario must turn clean on each engine once implemented; negative mutations must fail them; refusal latency reported as exploratory until a counted campaign. Three-way review. |
| Dependencies | ObjectID non-reuse (AFR-R-34, PR #260): "absent stays absent" rests on it, and C7-C9 there show it does not hold after some failovers; AFR-R-33 for "the WAL prefix is the history"; the cut-off-primary stale-read gap (CORE_CONTRACTS 5, R-2) is not closed by this. |
| Decision for cody | **Accept R-U7-1..R-U7-7 with M-U7 and P-U7-1..P-U7-3 as the contract direction** (recommended): every reply produced after the owner consults object state waits until the writes it observed are durable at the request's class, whatever its status; client mutation admission moves before the lookup (M-U7, which amends S1's R1 placement); only a read refused for lack of waiter room and `E_FENCED` stay immediate after a lookup, each revealing one named, bounded fact; an unknown outcome is resolved through the session, never by an unsequenced resend; `allow_undurable` and `Durability::APPLIED` opt out as specified. Rust first; C++ after B1. |

What was run versus read:

- **Ran:** `experiments/u7_refusal_durability/repro.py` scenarios `refusal`, `existence`, `overload` against
  `snc_server` (C++, Release, built at 0948576) and `refusal`, `existence` against `snc_rs_server`, 3 runs each; and
  `rust/examples/u7_refusal.rs`. Output in `experiments/u7_refusal_durability/output.txt`.
- **Read:** `src/core/shard.cpp`, `src/types/account.cpp`, `src/net/server.cpp`, `src/core/engine.cpp`,
  `rust/src/shard.rs`, `rust/src/account.rs`, `rust/src/bin/snc_rs_server.rs`, `docs/CORE_CONTRACTS.md` sections 3-6,
  `rust/README.md`, the comparison plan on PR #256's branch. External sources in section 4.
- **Not done:** latency measurement of the rule (section 6 is reasoning), replication-mode repro, any multi-shard
  or follow-up repro, a repro of `E_FENCED` carrying a version (section 8, A-2, from code only).

## 1. The gap

FACT. A mutation in both engines runs in shard order: lookup, checks, `validate` (which reads the payload), then
`apply` and a WAL append. A later operation on the same shard sees the applied state at once (CORE_CONTRACTS section 3,
stage APPLIED). Success replies and default reads wait for the object's last LSN to be `durable()` (in C++ that
includes the standby's ack in sync mode, `shard.h:556-560`). Refusals do not wait: `run_exec` returns them with
`wait_lsn = 0` (`shard.cpp:581-622`), and Rust's `reply(..., 0)` does the same (`rust/src/shard.rs:300-320`).

So: balance 100 durable; `withdraw 100` applied and logged, not yet durable; `withdraw 50` is refused
`INSUFFICIENT_FUNDS` and the refusal is sent; a crash loses the first withdraw (it was never acknowledged, so losing
it is allowed). The client now holds a refusal that the recovered state (balance 100) contradicts.

The same holds for request errors answered after the lookup (finding U7-A): `E_BAD_ARGS` or `E_UNKNOWN_OP` for an
ID is only ever produced when an object with that ID is in memory, so it reveals an object whose create may be
undurable; and some carry its version.

FACT. Nothing in the repository specifies this. CORE_CONTRACTS section 3 says only that "a refusal before
[ACCEPTED] changes nothing"; R-1 and R-2 (section 5) cover `OK` reads; the durability classes (section 4) cover
mutations. The spec's execution sequence completes a refusal with "nothing changed" (`rust/README.md` U-7).

INF. A refusal is a read: it reports a property of the state it observed. Under linearizability (EXT: Herlihy and
Wing, "Linearizability: A Correctness Condition for Concurrent Objects", TOPLAS 1990) every completed operation,
including one that returns a failure value, must take effect at a point consistent with the object's history. If
the history that survives the crash is the durable prefix, a refusal that observed a non-durable write has no
linearization point in it.

## 2. Reproduction (step 1)

FACT (ran). Details and raw output: `experiments/u7_refusal_durability/README.md`, `output.txt`. The crash point is a
frozen filesystem's image (every completed write durable, the held request's not), so the results are deterministic.

| Scenario | Probe | C++ `snc_server` | Rust `Shard` API | Rust `snc_rs_server` | Recovered |
| --- | --- | --- | --- | --- | --- |
| refusal (W = withdraw 100 held) | withdraw 50 | `E_APP INSUFFICIENT_FUNDS` v2, at once | released | withheld | balance 100, v1 |
| | deposit, `expected_version` 1 | `E_VERSION_CONFLICT` v2, at once | released | withheld | |
| | default read (control) | withheld | pending | withheld | |
| existence (H = create held) | deposit with 3-byte args, H's ID | `E_BAD_ARGS` **v1**, at once | released, v1 | withheld | H: `E_NOT_FOUND` |
| | op 9999, H's ID | `E_UNKNOWN_OP`, at once | released | withheld | |
| | create op as exec, H's ID | `E_UNKNOWN_OP`, at once | (not probed) | withheld | |
| | op 9999, never-minted ID (control) | `E_NOT_FOUND` | (not probed) | withheld | |
| overload (C++ only, `--waiter-budget-bytes 1`, W held) | O1 deposit 1 | `E_OVERLOADED` **v2**, at once | n/a | n/a | v1 |
| | O2 deposit 1, never-minted ID | `E_NOT_FOUND`, at once | | | |
| | O3 withdraw 1 (fails `validate` on W's undurable balance 0) | `E_APP INSUFFICIENT_FUNDS` v2, at once | | | |

H's ID is predictable (next sequence of the same lease). Every C++ and library row marked "at once" or "released" is
a violation: the recovered state contradicts it. The Rust server shows none only because its shard thread commits a
whole batch before answering (`snc_rs_server.rs:121-146`) and the commit blocks, so the probes never ran (D-8).

The overload rows are finding U7-C as a fact: under the same pressure, O1 versus O2 tells a present ID from an absent
one, and O1 versus O3 tells whether `validate` passed on undurable state, with no data in the reply at all.

## 3. Classification of every reply (step 2), by code path

A reply's class is decided by **where it is produced**, not by its status code:

- **P, pre-state:** produced before the owner consults any object's state (lookup, peer lookup). Depends on the
  request, the static registry, or node/placement state only. A create's checks are P: no existing object is read
  (`validate` runs on a fresh zeroed object).
- **L, post-lookup outcome:** produced after a lookup, as a definite answer: `OK`, `E_NOT_FOUND`, and every refusal
  or request error reached after the lookup. Its emission reveals the lookup's result (existence, type, version,
  payload), whatever the status says.
- **N, non-outcome:** no answer about the object. Pre-state ones are fine as they are. Post-lookup ones are the U7-C
  problem; section 5 (M-U7, R-U7-4) leaves exactly two.
- **D, already gated:** session replays.

### 3.1 C++ (line numbers at 0948576)

Order in `run_exec` (`shard.cpp:540-711`): role (N) → session replay (D) → serving (N) → **lookup** `:572` →
`E_NOT_FOUND` → `E_UNKNOWN_OP` → `E_TYPE_MISMATCH` → follow-up op from a client → `max_args` → version → `validate`
→ exchange budget (N) → admission (N) → apply. `run_delete` (`:788-870`): serving → **lookup** → version → `validate`
→ admission. `run_create` (`:715-786`): replay → serving → type → args → admission → alloc → `validate` on the new
object → apply (no lookup of an existing object).

| Reply | Site | Class | Waits today |
| --- | --- | --- | --- |
| wire: bad kind, bad INDEX body, sequenced INDEX | `server.cpp:114`, `:161` | P | no |
| `E_SHUTTING_DOWN` | `engine.cpp:1716-1781` | N, pre-state | no |
| `E_STANDBY`, `E_STALE`, `E_MOVED`, `E_MIGRATING`, `E_NOT_OWNER` | `shard.cpp:135, 144, 165, 225, 385, 543-557, 1314` | N, pre-state | no |
| `E_OVERLOADED`, pre-state (follow-up backlog, pending budget, forwarded) | `shard.cpp:216, 440, 1511, 1551, 1592, 1720`; `engine.cpp:1688` | N | no |
| `E_OVERLOADED`, **post-lookup** (exchange budget, admission R1, answer-wait budget) | `shard.cpp:647, 288-296` via `:655`, `:327-343` | N | no; **carries the object's version** (set at `:608`), and its status reveals presence and the `validate` outcome (overload repro). Under rev 3: R1 moves before the lookup (M-U7); exchange becomes L (waits); answer-wait stays N only for reads (P-U7-1) |
| `E_NO_MEMORY`: create alloc, external args | `shard.cpp:746, 1407, 1501, 1704` | N, pre-state | no |
| `E_NO_MEMORY` from `reserve` in `validate` | `shard.cpp:2839` | N, post-lookup | no; carries the version. Under rev 3: L (waits) |
| `E_FENCED` (waiters at fencing) | `shard.cpp:2164-2169` | N, post-lookup, **unknown outcome** | n/a; the LOCAL waiter keeps `r.version` (8, A-2). Under rev 3: N (P-U7-2) |
| replayed outcome, `E_REPLAYED_OLD` | `shard.cpp:1190-1203` | D | **yes** (session record) |
| create: unknown type, args length, `validate` (layout, lengths, negative balance) | `shard.cpp:724, 729`; `account.cpp:40-43` | P | no |
| `E_NOT_FOUND`, tombstone | `shard.cpp:574-576, 795-796` | L | **yes**, unless `allow_undurable` |
| `E_NOT_FOUND`, absent | same | L, observed nothing undurable (8, "breaking it") | not needed |
| `E_UNKNOWN_OP`, follow-up op from a client, `max_args` | `shard.cpp:581, 591, 606` | **L** (U7-A; existence repro) | no |
| `E_TYPE_MISMATCH` | `shard.cpp:585` | L | no |
| `E_VERSION_CONFLICT` | `shard.cpp:611, 801` | L | no |
| `validate` request checks: length, amount <= 0, email length, transfer to self or null | `account.cpp:60, 70-72, 89-91, 107-109, 221-223` | **L** (reached after the lookup; carry the version) | no |
| `E_APP` INSUFFICIENT_FUNDS, OVERFLOW, BUSY, NOT_EMPTY | `account.cpp:74, 92, 133, 225, 228, 232` | L (transfer also reads the `local()` peer) | no |
| `E_TOO_LARGE` from `reserve` | `shard.cpp:2836` | L | no |
| `E_UNKNOWN_OP` from System types' `refuse` | `session.cpp:10`, `slot_state.cpp:10` | L (reached through `validate`) | no |
| index lookup results | `shard.cpp` `index_lookup`, `serve_index` | read; wrongly listed as safe here before: it hid an object during any undurable write (AFR-R-36). Now waits for the state it observed (CORE_CONTRACTS R-5, #309) | n/a |

Not client replies: the migration verbs' statuses (`shard.cpp:3924-4268`, admin protocol between nodes) and
`net/client.cpp`, `net/cluster_client.cpp`. Follow-up results: section 8, A-1.

### 3.2 Rust

Order in `execute` (`shard.rs:301-342`): **lookup** → `UnknownOp` → `TypeMismatch` → `BadArgs` (length) → version →
`validate`. `delete` (`:344-366`): lookup → version → `validate`. `create` (`:280-299`): no lookup.

| Reply | Site | Class | Waits today |
| --- | --- | --- | --- |
| wire: sequenced flag, unknown kind | `snc_rs_server.rs:182, 195` | P | no (sent after the batch commit anyway) |
| create: `TypeMismatch`, `BadArgs`, `validate` | `shard.rs:283, 288, 292`; `account.rs:110-118` | P | no |
| `NotFound`, tombstone / absent | `shard.rs:262-268` | L | tombstone yes |
| `UnknownOp`, `TypeMismatch`, `BadArgs` (length) | `shard.rs:307, 310, 313` | **L** | no |
| `VersionConflict` | `shard.rs:316, 349` | L | no |
| `validate`: `BadArgs` checks, `App` INSUFFICIENT_FUNDS, OVERFLOW, NOT_EMPTY | `account.rs:102-105, 143-160, 183, 197` via `shard.rs:319, 355` | L | no |

Rust has no class N or D replies.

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

To be added to CORE_CONTRACTS beside R-1..R-5 once ruled; numbering is provisional. "Durable at the request's class"
means the same `durable()` point a default read waits for: LOCAL_DURABLE, or HA_DURABLE in sync mode. "The lookup" is
the owner's first consultation of object state for the request (the target's map lookup; a create has none).

### 5.1 Release rules

- **R-U7-1 (post-lookup replies wait).** In the default mode, every reply the owner produces after the lookup,
  **whatever its status**, is released only when every write it observed is durable at the request's class, with the
  two exceptions of R-U7-4. "Observed" is every object the owner looked up for the request, including a tombstone and
  a `local()` peer, at its last LSN at that moment; an absent object contributes nothing. An implementation may
  over-approximate with the shard's last logged LSN. This covers `OK`, `E_NOT_FOUND`, request errors, refusals, and
  post-lookup resource statuses (the exchange-budget `E_OVERLOADED`, `E_NO_MEMORY` and `E_TOO_LARGE` from `reserve`).
- **R-U7-2 (linearization).** A class L reply takes effect at its execution point in the owner shard's order, like a
  read. With R-U7-1, every covered crash leaves a history that contains every write the reply observed, so the reply
  has a valid linearization point in it; writes after that point that the crash loses were never acknowledged.
- **R-U7-3 (pre-state replies).** A reply produced before the lookup is released at once. Its status and content
  depend only on the request, the static type registry, and node-wide state (role, placement, shard-wide resource
  counters); they are the same for every state of the target object, including its absence.
- **M-U7 (mechanism: admission before the lookup).** A client's logged mutation or delete is admitted (S1's R1 check,
  WAL bytes plus, in DURABLE mode, its answer waiter) **before the lookup** and after the session replay and serving
  checks, from static worst cases: the op's type `max_size`, the peer and session record bounds, the op's
  `max_result`. The reservation is held through the request and released at once if its reply does not wait. Since
  every client mutation and delete then holds a waiter, its post-lookup reply can always wait (R-U7-1); the only
  post-lookup admission refusal left is a read's (R-U7-4). Creates already admit before touching any object
  (`shard.cpp:736-742`). This **amends S1's accepted R1 placement** ("after validation and before their first
  change", `docs/S1_ADMISSION.md:30`); the exchange gate keeps D.1's accepted placement after `validate`
  (`FOLLOWUP_INTAKE_DESIGN.md` 3.9.1) and becomes a class L reply that waits.
- **R-U7-4 (the two immediate post-lookup replies, with named permissions).** No-data rule for both: version 0,
  empty result, app code 0.
  - **P-U7-1.** A READ refused `E_OVERLOADED` because no waiter room is left for its reply
    (`admit_answer_wait`, `shard.cpp:321-343`) is released at once: waiting needs the room that is missing. Under
    R-U7-1 every post-lookup reply of a read waits under the same condition, so this refusal happens exactly when the
    target ID is in the owner's map (live or tombstone) and its last write is not yet durable, and the budget is
    full. **Permitted exposure:** that one fact. Not revealed: version, payload, whether the read would have
    succeeded. Eliminating it would mean reserving a waiter for every read before the lookup, which refuses reads of
    quiet objects whenever writes fill the budget, the read refusals S1 removed after CP-1A; not recommended.
  - **P-U7-2.** `E_FENCED` is released at once: the primary was replaced and the durability point will never come.
    It replaces any reply that was waiting, so it happens exactly when a reply to this request was pending
    durability. **Permitted exposure:** that fact (for an exec or delete: the ID was in the map with an undurable
    observed write, or the request's own mutation was pending). It is an unknown outcome (R-U7-7), and the new
    primary's answer supersedes anything inferred from it.
  - **P-U7-3 (timing, outside the contract).** How long a reply took reveals whether it waited, the same fact as
    P-U7-1. The contract covers statuses and contents, not latency; no system that acknowledges after durability
    hides it.
- **R-U7-5 (the three request modes).**

  | Request | Success reply | Class L refusal or error | Pre-state reply, P-U7-1/2 |
  | --- | --- | --- | --- |
  | **default**: `Durability::DURABLE`, no `allow_undurable` | waits for its own record (mutation) or the observed writes (read) | waits for the observed writes (R-U7-1) | at once |
  | **`allow_undurable`** (any request) | a read: at once, from applied state; a mutation: as its durability mode says | at once; `durable` false unless the observed writes were already durable | at once |
  | **`Durability::APPLIED`** (mutations) | at once, at APPLIED (CORE_CONTRACTS 6.1); lost by any crash | at once, same flag rule | at once |

  APPLIED mutations reserve no waiter under M-U7 (as today) and need none. Rationale for APPLIED opting out: such a
  request already accepts a success a crash can undo; holding its refusal longer than its success would be
  inconsistent. Creates ignore APPLIED and always wait (`shard.cpp:784`); their checks are pre-state.
- **R-U7-6 (reply flag).** A class L reply released under R-U7-1 carries `durable = 1`, the meaning the flag already
  has for reads ("the state this reply reports is durable").

### 5.2 What a client knows, and when it may resend (U7-B)

- **R-U7-7.** Every reply falls in exactly one row. A client may resend only as the row says.

  | Reply | The client knows | Resend |
  | --- | --- | --- |
  | `OK`, class L refusals and errors, `E_REPLAYED_OLD` | the outcome | no resend needed |
  | `E_OVERLOADED` **without** `replayed`, `E_NO_MEMORY`, `E_STANDBY`, `E_STALE`, `E_MOVED`, `E_MIGRATING`, `E_NOT_OWNER`, `E_SHUTTING_DOWN` | **this attempt was not executed** (FACT: each is produced before the request's first change: S1's R1 proof for admission, `docs/S1_ADMISSION.md` 3; the others before execution). It says nothing about earlier attempts of the same request | may resend under the normal request contract: a sequenced request with its sequence, an unsequenced one as before (this attempt added nothing) |
  | `E_OVERLOADED` **with** `replayed` | applied earlier; answer not ready | only with the same sequence (RETRIES.md, S1.2) |
  | `E_FENCED`; a lost connection or a timeout | **unknown**: applied or not | a sequenced request: resend with the same sequence to the new primary, whose session decides (RETRIES.md), within the session's limits (TTL R11; an async failover can lose the session, CORE_CONTRACTS 6.1). An unsequenced mutation: **must not be resent blindly**; reconcile (read the object on the new primary, or an application check) or report it in doubt. A read: resend freely |

  Revision 2's "a refused mutation changed nothing, so a resend is safe" applies to the definite rows only.
  FACT: the shipped `net::Client` already conforms: it keeps and resends unanswered requests only when sessions are
  on (`client.cpp:200-205`, `fail_over` returns false without a session, `:208-209`), so its resends carry their
  sequence; without a session it reports the failure.

## 6. Latency, batching and deadlock (step 4)

All INF from the code; nothing measured.

- **When R-U7-1 costs anything:** only when an observed object has a write in flight (its last LSN above the durable
  LSN). A reply about a quiet object is answered exactly as now; an absent object never waits.
- **What it costs then:** the wait for the group commit already scheduled for that write. No new WAL bytes and no
  extra flush or fsync: replies log nothing. In C++ at most the 50 us timer plus one device write (`snc.h:372`,
  `storage.cpp:645`), as for the write it follows and for a default read today; in sync mode plus the standby's ack.
- **M-U7's cost:** the same arithmetic as R1 today, one check earlier. Differences only under WAL or waiter pressure:
  a mutation that would have ended in `E_NOT_FOUND` or a refusal is refused `E_OVERLOADED` instead (definite
  non-execution, resend later), and a waiting refusal now holds a waiter (counted in the budget). No extra refusals
  of reads, and no change when budgets have room.
- **Request errors now included:** malformed requests to objects with a write in flight pay the same wait. Rare.
- **Shard throughput:** unchanged in C++ (a waiting reply is a deferred waiter, `complete_local`,
  `shard.cpp:461-474`; the shard keeps executing). Memory: one waiter (256 bytes, no result) per waiting reply.
- **No deadlock:** a waiting reply depends only on its shard's WAL reaching an LSN already appended, which group
  commit always reaches (in sync mode also the standby's ack, as for default reads; a blocked standby ends in DEGRADE
  or `E_FENCED`). A mutation's waiter is reserved before the lookup (M-U7), so it never needs room it lacks; a read
  that lacks room is refused at once (P-U7-1). Nothing waits for a resource that only its own release frees.
- **Rust today:** no visible change in `snc_rs_server` (it answers after the batch commit) and no admission to move.
  In the library: set the wait to the object's last LSN for every reply after the lookup in `execute` and `delete`;
  `Pending` enforces the rest. Rust ops read only their target, so that LSN is exact. When Rust gains admission
  (Stage B), it is built before the lookup from the start (M-U7).
- **C++ (after B1):** `run_exec`/`run_delete` set `wait_lsn` once at the lookup (object or tombstone last LSN, raised
  by any `local()` peer looked up, tombstone included); R1 moves before the lookup; P-U7-1/P-U7-2 replies and every
  pre-state reply clear `version`, `result`, `app_code`.
- **Workloads that notice it:** refusal-heavy hot keys (insufficient-funds bursts, optimistic-concurrency retries):
  refusal latency rises from memory speed to commit latency. HYP: this also damps retry spinning on versions that
  are not yet durable. X-3 already excludes refusal-dependent cells from counted Rust/C++ runs until both engines
  implement the ruling.
- **Measurement to do (exploratory first):** refusal latency p50/p99 and ops/s with a refusal-heavy hot-key mix, with
  and without the rule; refusal counts under budget pressure with R1 before and after the lookup.

## 7. Test plan (step 5)

For each engine, run after it implements the ruled contract (Rust in its slice; C++ after B1):

1. **Crash repro, `refusal`:** no violation; P1/P2 withheld until the crash; P3 control withheld; P4 answered. 20 runs.
2. **Crash repro, `existence`:** E1-E3 withheld until the crash (the client sees nothing for them); E4 control
   answered `E_NOT_FOUND` at once. 20 runs.
3. **Crash repro, `overload` (C++):** O1, O2 and O3 all `E_OVERLOADED` at once with version 0: the same status for a
   present ID, an absent ID and a request that would fail `validate` (M-U7). 20 runs.
4. **P-U7-1 bound:** under a full waiter budget, a read of an ID with an undurable last write is `E_OVERLOADED`; a
   read of an absent ID is `E_NOT_FOUND`; a read of a quiet object is `OK`. Nothing else differs (no version, no
   result in the refusal).
5. **Library test (Rust):** `u7_refusal.rs` as a test: P1, P2, E1, E2 `ready` = `Err(Pending)` until `commit`, then
   `durable = true`.
6. **Modes:** with `allow_undurable`, and separately with `Durability::APPLIED`, P1/P2 return at once with
   `durable = false`; under default mode they wait (the R-U7-5 table, cell by cell).
7. **Quiet object:** a refusal or request error on an object whose last write is durable returns at once.
8. **Pre-state stays immediate:** create with an unknown type or bad args, wire errors: answered while the freeze holds.
9. **Peer (C++):** a same-shard transfer refused `OVERFLOW` from the peer's undurable state waits for the peer's LSN;
   so does `BUSY` with an undurable tombstone as `to`; an exchange-budget refusal after `validate` waits too.
10. **Tombstone:** `E_NOT_FOUND` after an undurable delete waits (already true; keep it pinned).
11. **Replication (C++):** in sync mode, a refusal after an undurable write waits for the standby's ack; fencing the
    primary while it waits turns it into `E_FENCED` with no data.
12. **Unknown outcome (R-U7-7):** a sequenced mutation answered `E_FENCED` and resent with the same sequence to the
    promoted standby applies at most once (both when the first attempt reached the standby and when it did not); a
    sessionless `net::Client` reports the failure and does not resend.
13. **Sequenced duplicate under M-U7:** a resend of an applied request under full budgets gets its session answer
    (or `E_OVERLOADED` with `replayed`), never a plain refusal (invariant 18).
14. **Negative mutations:** remove the wait on (a) version conflict, (b) `validate` rejections, (c) post-lookup
    request errors, (d) the peer LSN; move R1 back after `validate`; restore the version in a non-outcome: the
    matching tests must fail.
15. **Differential:** compare statuses and the `durable` flag under the ruled contract; during the gap the C++ side
    is expected to differ (X-3), and the test must not pin Rust to it.
16. **dm-log-writes power-loss runs:** extend `rust/durability/rs.py` so a refusal acknowledged before a mark is judged
    against the replayed image.

## 8. Breaking the rule, and adjacent findings

Attempts to break revision 3 (INF from code unless marked):

- **`E_NOT_FOUND` after an undurable delete:** the tombstone stays in the map until the delete is durable
  (C++ `shard.cpp:841-869`, Rust `commit`), and the reply waits for its LSN (FACT, code). Holds.
- **`E_NOT_FOUND` for an object whose create is undurable:** cannot happen; the object is in the map, so the reply
  is about the object and waits. Holds.
- **`E_NOT_FOUND` for an absent object:** immediate, because nothing undurable was observed. Holds **only if IDs are
  never reused** (AFR-R-34, PR #260 C7-C9 show reuse after some failovers). Dependency, not solved here.
- **A post-lookup refusal needing a waiter it cannot get:** for mutations and deletes, impossible under M-U7 (the
  waiter is reserved before the lookup); for reads, P-U7-1. No other post-lookup reply is immediate.
- **M-U7 versus invariant 18:** admission before the lookup must come after the session replay check, or a
  duplicate could get a plain `E_OVERLOADED` and be resent as new work. Stated in M-U7; test 13.
- **Pre-state replies revealing state:** they depend on shard-wide counters (WAL buffer bytes, waiters, exchanges),
  which aggregate all in-flight work on the shard, not the named object. Same answer for a present and an absent ID
  at the same instant. Holds; they reveal load, which the contract does not hide.
- **P-U7-1 revealing more than stated:** a read's possible replies all wait under one condition (target in the map
  with an undurable last write), so the refusal cannot depend on the read's would-be outcome. A read with
  `expected_version` gets `E_VERSION_CONFLICT`, also class L, under the same condition. Holds.
- **E_FENCED after a waiting refusal:** a mutation refused under R-U7-1 and then fenced is reported unknown although
  it changed nothing. Safe (R-U7-7 resolves unknown by sequence or reconciliation), only pessimistic.
- **Unlogged ops** answer at once from applied state (`shard.cpp:666-672`) and would leak like a read; the only one
  registered is a follow-up (`account.cpp:405`), never a client reply. R-U7-1 covers any future client one.
- **Timing:** see P-U7-3; not claimed.
- **Sync mode, standby blocked:** a class L reply waits like a default read; both end with the grant or `E_FENCED`.

Adjacent findings:

- **A-1, follow-ups decide on undurable state (INF from code, not reproduced).** `run_emit` runs follow-ups with
  `allow_undurable = true` (`shard.cpp:3413-3416`). A credit to an account whose delete is applied but not durable
  gets `E_NOT_FOUND` and routes the fail op (refund) at once (`shard.cpp:3526-3535`). If a crash loses the delete,
  the account exists, the source has a durable refund, and the transfer reads as refused against an account that was
  never deleted. Money is conserved. Owner: transfers/follow-up contract; needs its own ruling. **Ruled and corrected**
  (cody, 2026-12-29, S3-2 in `RUST_STAGE3_DESIGN.md`): the fail op waits for the state it reports.
- **A-2, non-outcomes carry object data (C++).** Post-lookup `E_OVERLOADED` and `E_NO_MEMORY` carry the version set at
  `shard.cpp:608` (FACT for `E_OVERLOADED`, overload repro); `E_FENCED` keeps the waiter's `r.version`
  (`shard.cpp:2164-2166`, INF from code). Fixed by M-U7 and R-U7-4's no-data rule when C++ implements them.
- **A-3, cut-off primary.** A primary cut off before it learns of a newer term can refuse from state the new primary
  has overwritten, exactly as it can serve stale reads (CORE_CONTRACTS 5). R-U7-1 does not close that.

## 9. Unresolved

- No measurement of the rule's cost (section 6 is reasoning), including how often M-U7 turns a refusal into
  `E_OVERLOADED` under pressure.
- M-U7 amends S1's accepted R1 placement; it needs its own acceptance (cody, after Codex) alongside R-U7.
- The repros cover one shard, no replication, no follow-ups; A-1 and the `E_FENCED` half of A-2 are not reproduced.
- "Absent stays absent" depends on ObjectID non-reuse, which PR #260 shows can fail after some failovers.
- Slot moves and shard-count remap were not analyzed for "absent means durably absent" (they refuse before the
  lookup while a slot is sealed or staged).
- Whether `Durability::APPLIED` should opt out (R-U7-5) is a judgment call; the alternative is `allow_undurable` only.
