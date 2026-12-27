# AFR-R-06: a resend runs twice after its session expired

Status: **ACCEPTED 2026-12-27** (cody: "Yes to all 5.", `docs/handoff/AFR_R06_Owner_Decision.md`); built in PR #706. Was: **PROPOSED, rev 2** (Codex HOLD at `5cc81e9`, comment 8109426015: SE-4 on an elapsed clock, OPEN-only eligibility, regression oracle; section 12), docs only. No engine code until cody gives a build go. Nothing here changes a
contract until cody decides SE-1 to SE-5 (section 0), after Codex's and Duet's recommendations.

Labels: **FACT** (read in code at `797ce84`, or run), **EXT** (another system's documented
behaviour, cited), **INF** (inferred, not run), **UNRESOLVED**.

## 0. Summary and owner decisions

A sequenced request that a primary applied and acknowledged runs a second time if the client
resends it after its session was deleted. Sessions are deleted by wall-clock age at checkpoints, so
a clock step on one node, or a standby whose clock runs ahead when it is promoted, deletes them
early. Reproduced with real processes, 3 of 3 each, both ways (section 3). The cause is one rule:
**a sequenced request whose session the shard does not hold is run as new work** (section 2). The
clock only decides how often that rule is reached.

Recommended fix: the client opens a session and gets a server-issued SessionID (an ObjectID, never
reused); a sequenced request names it; a request naming a session the shard does not hold is
refused with a new status, `E_SESSION_EXPIRED`, and never run. Expiry then affects availability
only, never safety, whatever the clocks do. This is the design `CORE_CONTRACTS.md` section 10
already proposes (G-1 to G-7) and the option `SNC_GUARANTEES.md` AFR-D-05 recommends, cut to the
smallest change that closes R-06.

| # | Decision | Recommendation |
|---|---|---|
| SE-1 | A sequenced request whose session the owner shard does not hold is refused `E_SESSION_EXPIRED` and never run (G-3, D-2). Every unanswered request of that session is then in doubt. | **Yes.** It is the only rule that makes expiry safe; everything else only moves the window. |
| SE-2 | Sessions are opened by a new request kind `OPEN` and named by a server-issued SessionID (the session object's ObjectID). The sequenced prefix becomes `{SessionID (16 bytes), seq (8)}`; the client-chosen `client_id` goes away (AFR-D-05 option a, D-5). | **Yes.** A client-chosen ID cannot tell "new" from "expired" (section 6, option D); ObjectIDs are never reused by construction. |
| SE-3 | Upgrade is a cutover: servers and clients together; sessions in existing data directories stay until they expire and are never matched again; requests in flight at the cutover are in doubt. No durable format changes. | **Yes.** Same cutover rule as the primary lease (#620). |
| SE-4 | Expiry keeps the wall clock as its idle policy, behind one grace gate on an elapsed clock: a node runs no expiry pass until one TTL of `CLOCK_BOOTTIME` has passed since it started serving as primary (set before recovery, reset at promotion). | **Yes.** Without it, the skewed failover of section 3 turns every resend into `E_SESSION_EXPIRED`; safe after SE-1, but it throws away the dedupe the failover needed. An elapsed clock, so no wall-clock step can shorten the grace (rev 1 used wall time; Codex item 1). |
| SE-5 | `net::Client` and `ClusterClient` open sessions lazily per owner shard; on `E_SESSION_EXPIRED` they report each unanswered sequenced request of that session to the caller as in doubt, open a new session for new requests, and never resend an in-doubt request on the new session (G-5). | **Yes.** An automatic resend on a new session is the same double apply one level up. |

## 1. The gap, still open

- **FACT.** `docs/SNC_GUARANTEES.md`: AFR-R-06 "Session expiry by wall clock inside checkpoints",
  **DEFECT**, double apply, high; guarantees G-22 (VIOLATED) and G-46 (VIOLATED); KNOWN-VIOLATION,
  "the fix is the session redesign (AFR-D-05)".
- **FACT.** The code at `797ce84` is as the register describes (section 2). `test_session_ttl`
  (`tests/test_replication.cpp:1594-1640`) still asserts the double apply as characterization.
- **Why R-06 and not R-13.** AFR-R-13 (`PROMOTE` with no term guard) is the other ranked candidate.
  FACT: since AFR-R-56 S2 (#692), under witnesses `PROMOTE` must name `<term> <uuid>` (or
  `FORCE <term>`), the term must be this node's term + 1, and a witness promotion needs proof from
  this process (`tools/snc_server.cpp:2134-2165`). The bare `PROMOTE` is accepted only without
  witnesses, where there is no term at all. INF: in the supported HA configuration (a sync pair with
  witnesses) R-13 is closed by S2; its register row is out of date, which is for the queue thread,
  not this PR. R-06 is reachable in a supported configuration (section 4), so it is the more serious
  open gap.

## 2. Root cause

- **FACT.** `Shard::replay_if_seen` (`src/core/shard.cpp:1237-1240`) returns "not seen" when
  `find_session` finds no session, and the request runs.
- **FACT.** `Shard::record_session` (`:1263-1290`) creates a new session when none exists, at
  `last_seq` = the request's seq. So "never had a session" and "had one, deleted" are the same state.
- **FACT.** `touched_s` is `::time(nullptr)` at the last sequenced write (`:1286-1287`,
  `src/core/session.h:24`). `Engine::checkpoint` on a primary deletes every session with
  `touched_s + ttl < now` (`src/core/engine.cpp:1802-1807`, `shard.cpp:1295-1310`); the deletes
  replicate. A standby never expires, so after promotion the new primary judges the old primary's
  `touched_s` with its own clock.
- **INF.** Every way to reach the rule is a way to delete a session the client still relies on: a
  forward clock step on the primary, a promoted standby whose clock is ahead, or a client that is
  silent for longer than the TTL (policy, but still a silent double apply rather than a refusal).

## 3. Reproduction

`experiments/afr_session_expiry/` (README, outputs). C++ `snc_server` at `797ce84`, real processes.
A preloaded shim adds an offset to `time()` in the matching process only.

| Case | Steps | Result |
|---|---|---|
| step | one node, `--checkpoint-s 1`; deposit 100 as client 77 seq 1, OK; resend, replayed; the node's `time()` steps +7,200 s; 2.5 s later resend seq 1 | **OK, not replayed; balance 1000 to 1200. 3 of 3.** FACT |
| step control | same, no step | replayed; 1000 to 1100. 3 of 3. FACT |
| skew | `tests/test_health.py` sync pair with three witnesses, `--checkpoint-s 1`, node 1's `time()` +7,200 s from the start; deposit on node 0, OK; SIGKILL node 0; witnesses promote node 1; resend seq 1 to node 1, as `net::Client` does after a failover | **OK, not replayed; 1000 to 1200. 3 of 3.** FACT |
| skew control | same, no skew | replayed; 1000 to 1100. 3 of 3. FACT |

The skew case is the one sessions exist for: a resend across a failover. No time passed for the
client; two nodes disagreeing by more than the TTL was enough.

**Rust engine. FACT:** it has no sessions. `snc_rs_server` refuses any request with the sequenced
flag `E_BAD_ARGS` (`rust/src/bin/snc_rs_server.rs:189-191`), so it does not share the defect. When
it gains sessions it should start from SE-1 and SE-2.

## 4. Reachability

- **FACT.** Expiry runs only inside `Engine::checkpoint`: periodic with `--checkpoint-s` (Profile A
  runs 60 s, `bench/pilot_plan.json`), and at recovery after a remap, orphaned streams, a fresh
  directory or a hole (`engine.cpp:1561-1564`). Without either, sessions never expire and grow
  without bound (CORE_CONTRACTS 7, "Horizon").
- **INF.** So any server that checkpoints is exposed to: an NTP step or manual clock change of more
  than TTL minus the client's idle time (default TTL 3,600 s); a standby clock ahead by that much at
  promotion; a VM resumed after a long pause (out of contract for leases under G-46, but not for
  this, which needs no lease); a client idle longer than the TTL. G-46 says no safety property may
  depend on clocks; this one does.

## 5. Prior art

- **EXT, Raft dissertation** (Ongaro 2014, section 6.3; LaTeX source `github.com/ongardie/dissertation`,
  `clients/clients.tex`, commit `0c10ea1`, CC-BY 3.0): "One option would be to allocate a new
  session for a client any time there is no record of it, but this would risk duplicate execution of
  commands that were executed before the client's previous session was expired. To provide stricter
  guarantees, servers need to distinguish a new client from a client whose session was expired. When
  a client first starts up, it can register itself with the cluster using the RegisterClient RPC.
  This allocates the new client's session and returns the client its identifier ... If a state
  machine encounters a command with no record of the session, it does not process the command and
  instead returns an error to the client." It also says expiry must be deterministic across replicas;
  LogCabin stamps the leader's time on each log entry.
  INF for SNC: SNC's as-built rule is the first sentence's option, with that risk. Deterministic expiry
  is already met differently: the primary decides and its deletes replicate. So SNC needs the
  registration and the refusal, not LogCabin's log timestamps.
- **EXT, ZooKeeper Programmer's Guide** (r3.9.0): the session is "a 64-bit number, that it assigns
  to the client"; "Session expiration is managed by the ZooKeeper cluster itself, not by the client";
  after expiry the client gets "session expired" and must create a new session.
- **EXT, Kafka KIP-360**: when the broker has lost a producer's state, later produce requests fail
  `UNKNOWN_PRODUCER_ID`; the old client behaviour (reset sequence to 0 and retry) is called unsafe
  because the retried batch may already have been written; the fix bumps the epoch through the
  server. The KIP also says a sequence-0 write from an unknown producer is not guaranteed to be free
  of duplicates. INF: a "refuse unless seq = 1" rule does not help SNC, because the lost answer can
  be seq 1's (section 6, option E).
- **EXT, Stripe idempotent requests** (docs.stripe.com/api/idempotent_requests, API v1): keys are
  removed after at least 24 hours, and "If you reuse a key after Stripe removes it, Stripe treats the
  request as new." INF: that is SNC's current behaviour, accepted by Stripe as a documented limit;
  SNC's G-22 asks for more, and section 3 shows the limit is not reached only by elapsed time.

## 6. Options

| | Option | Fixes R-06? | Cost |
|---|---|---|---|
| A | Never expire | yes | unbounded memory per client and shard; the default server already does this by accident |
| B | Keep tombstones of expired `client_id`s | yes, while kept | unbounded again; just a smaller record |
| C | Expire by a time all replicas agree on (LogCabin) | no: still "no record = new" | SNC's replicated deletes already give agreement |
| D | Explicit `OPEN` with the client-chosen `client_id`, refuse unopened | for well-behaved clients | no wire prefix change, but a client that reopens after expiry, reuses an ID, or collides with another client is silently double-applied or gets another client's replay; contradicts D-5 and the non-reuse rule Codex held on #260 (ID-A) |
| E | Refuse an unknown session unless seq = 1 (Kafka) | no | the lost answer can be seq 1's |
| **F** | **Server-issued SessionID (an ObjectID), refuse anything not held** | **yes, for any clock** | new request kind, 8 more bytes per sequenced request, one round trip per (client, shard) at start |

F is recommended (SE-1, SE-2).

## 7. Recommended design (F)

1. **OPEN.** New wire kind `OPEN = 7`, sent to an owner shard's port; empty body, no flags. The shard
   mints an ID it owns (the loop `record_session` already uses), creates a `System.Session` object
   with `last_seq = 0`, logs it, and answers OK with the ID in the response's ID field once the
   record is durable at the group's ack point (as a create). In process: `Engine` gains
   `open_session(shard)`.
2. **Sequenced requests** carry `{SessionID, seq}` (`wire::SeqPrefix`, 24 bytes);
   `ExecOptions::client_id` becomes `ExecOptions::session` (an ObjectID). The shard finds the session
   by `map_.find(session)`: type `kSessionTypeId`, not deleted, and `client_id == 0`. Only OPEN
   writes `client_id = 0`; every legacy session has a nonzero `client_id` (0 was refused,
   AFR-R-44), so a legacy session's ObjectID is never eligible, whoever learns it. A sequenced
   request with `seq == 0` is refused `E_BAD_ARGS` before the session check, since OPEN starts at
   `last_seq = 0` and seq 0 would otherwise replay OPEN's record.
3. **Not held means refused.** Where `replay_if_seen` runs today (before every refusal that invites a
   resend, INV 18), a session not held answers `E_SESSION_EXPIRED` (new status, value 20, after
   `E_LINEAGE`). Nothing is logged. `record_session` no longer creates; it only updates a held
   session.
4. **Index.** `System.Session`'s key extractor (`src/core/session.cpp`) returns no key when
   `client_id == 0`. Every path that indexes (live create, WAL recovery, checkpoint load,
   replication install, seed) goes through that extractor, so new sessions are indexed nowhere and
   legacy ones stay indexed as before until they expire. One line, no format change.
5. **Expiry** (SE-4): the engine records `serving_since` from `CLOCK_BOOTTIME` when it starts,
   before recovery (so recovery checkpoints are covered), and again at promotion; in memory only.
   `Engine::checkpoint` runs no expiry pass while less than one TTL of that clock has passed.
   After that, the idle rule is unchanged (`touched_s + ttl < now_s`, wall clock).
6. **Client** (SE-5): `enable_session()` takes no ID; the library opens a session per owner shard
   the first time it sends a sequenced request there, keeps the SessionID per shard (per group and
   shard in `ClusterClient`), resends unanswered requests with the same SessionID and seq after a
   failover exactly as today, and on `E_SESSION_EXPIRED` hands each unanswered request of that
   session to the caller as in doubt.

Side effects, INF: a resend that reaches a new owner after a slot move (D-3) is refused instead of
run (the session stayed on the source), which is G-7's "simplest safe rule"; the same after a
shard-count change, where a session can land on another shard than its targets. Both cost
availability, not safety.

## 8. What the fix would touch

- **Engines:** C++ only. Rust untouched (it refuses sequenced requests).
- **Wire (client port):** new kind `OPEN = 7`; new status `E_SESSION_EXPIRED = 20`; `SeqPrefix`
  from `{u64 client_id, u64 seq}` to `{ObjectID session, u64 seq}` (16 to 24 bytes). No version
  field exists (R12), so mixed versions are not supported: cutover (SE-3). Replication, seed, node
  link, admin and witness protocols unchanged.
- **Durable formats:** none. WAL records, checkpoint parts and the 48-byte `SessionV1` payload keep
  their layout; new sessions write `client_id = 0` and are not put in the `client_id` index
  (`kSessionIndexId` stays registered so existing directories load).
- **Existing data directories:** load unchanged. Their sessions are never matched by a new request
  (they have no OPEN-issued ID in any client) and are deleted by expiry like any idle session; with
  `session_ttl_s = 0` they stay, a bounded one-time leak.
- **Files:** `include/snc/wire.h`, `include/snc/types.h` (+ `status_name`), `include/snc/snc.h`
  (`ExecOptions`, `Engine::open_session`), `include/snc/net.h`, `src/core/session.{h,cpp}` (extractor),
  `src/core/shard.{h,cpp}` (`find_session`, `replay_if_seen`, `record_session`, `open_session`,
  `expire_sessions`), `src/core/engine.cpp` (OPEN dispatch, `serving_since_s`),
  `src/net/server.cpp` (OPEN, prefix), `src/net/client.cpp`, `src/net/cluster_client.cpp`,
  `bench/net_bench.cpp`, `bench/snc_load.cpp` (`--session ID` becomes a switch), tests that set
  `client_id` (`test_net`, `test_replication`, `test_resend_refusals`, `test_transfer`,
  `test_intake`, `test_s1_admission`, `test_create_ids`, `test_cluster`, `test_migrate`), and the
  docs `RETRIES.md`, `ROUTING.md`, `CORE_CONTRACTS.md` 7 and 10, `SNC_GUARANTEES.md` (R-06, G-22,
  G-46, D-05).

## 9. Trying to break it

| Case | Outcome under F |
|---|---|
| OPEN's answer lost; client opens again | a second session; the first is unused and expires. No sequenced request was sent under it. Safe. |
| OPEN acknowledged, primary dies (sync) | the session is on the standby (ack point is HA durable). Safe. |
| Async pair, OPEN or a write lost at failover | the promoted node lacks the session: refused, in doubt; or holds an older `last_seq`: a lost write's resend runs once (correct, as today). Safe. |
| Clock step forward, skewed promotion, long-idle client | refused `E_SESSION_EXPIRED`, in doubt. Safe. With SE-4 no session expires for one TTL of elapsed time after a start or promotion, whatever the wall clock does then, so failover resends dedupe as in the control run. INF, to be tested. |
| Wall clock steps forward just after promotion (Codex item 1) | the grace is elapsed time, so the step does nothing until it ends; then the idle rule may expire sessions at once: refused, in doubt. Safe. |
| Primary restarts or fails over more often than once per TTL (Duet D-2) | the grace restarts each time, so no session expires: liveness and memory only. Bounded: a new session needs an OPEN, which needs a serving primary, so growth is at most the sessions opened during the loop; the first run that lasts one TTL expires every idle one. Stated, not fixed: counting from the last READY would put witness state into expiry for little gain. |
| Legacy session's ObjectID named after the upgrade (Codex item 2) | `client_id != 0`: not eligible, refused. |
| `seq == 0` | refused `E_BAD_ARGS` before the session check. |
| Clock step backward | sessions live longer. Liveness only. |
| Guessed or forged SessionID | not held: refused. Held (IDs are sequential within a lease, so guessable): the attacker can advance or read replays of another client's session. **UNRESOLVED**, and not new in kind: any client on the port can already run any op on any object, and today's `client_id` is not bound to anyone either. Binding a session to a principal is AFR-D-07's, not this fix's. |
| A client reuses a SessionID after `E_SESSION_EXPIRED` | refused again; it cannot revive it, since the ID is never reissued. |
| Expiry while a request of that session waits for durability | can happen (a forward step after the grace). The applied request still answers once it is durable; a later resend of it is refused, in doubt. Safe under SE-1; no claim that touching at apply prevents it. |
| Request with a valid session to the wrong shard | `E_NOT_OWNER` as today (target ownership checked first, unchanged order). |
| Mixed versions during upgrade | old client's 16-byte prefix read as a 24-byte one by a new server: refused unless its bytes happen to name a held session. INF: needs `client_id`'s top byte to be the ObjectID format byte and a matching lease and sequence. Not ruled out, hence cutover only (SE-3). |
| Restore from backup | an older directory lacks later sessions (refused) or holds an older `last_seq` (a resend of a write lost by the restore runs again). The second is restore's declared history fork (#645), not this gap. |
| Duplicate detection (R-05, entry not bound to the request) | unchanged; a request fingerprint is still AFR-D-05/D-06 work. |

## 10. Tests that would prove it

1. `session_expiry.py` ported to the new protocol (Codex item 3): OPEN, the 24-byte prefix, the
   same SessionID for every retry. It asserts the first answer OK, the early resend replayed, the
   late resend `E_SESSION_EXPIRED` (step) or replayed (skew, inside SE-4's grace), and exactly one
   balance change. Plus a lost-answer case with several requests pending on one session: the
   connection drops, each request is resolved exactly once (replayed, applied or reported in
   doubt), and none is resent on a replacement session.
2. `test_session_ttl` inverted: after expiry the resend is `E_SESSION_EXPIRED`, balance moves once.
3. A request naming a never-opened ID, a deleted session's ID, or a non-session object's ID:
   refused, nothing logged.
4. OPEN then restart, then failover (sync): the session is held and dedupes.
5. SE-4: skewed promotion resends dedupe; a wall-clock step right after promotion expires nothing
   until the elapsed grace ends; after it, idle sessions expire; recovery checkpoints expire nothing.
5b. A known legacy session's ObjectID after the upgrade is refused; a new session survives
   recovery and replication and is absent from the `client_id` index; `seq == 0` is refused.
6. `net::Client`: an expired session reports in doubt and does not resend on the new session.
7. Existing dedupe suites pass with the new API.
8. Mutants: remove the refusal (create on absent again); gate SE-4 on wall time; accept
   `client_id != 0`; index `client_id == 0`; accept seq 0; let `record_session` create; resend in-doubt requests on the new session. Each must fail a test above.

## 11. Not in scope

R-05 request fingerprints, AFR-D-07 session-to-principal binding, moving sessions with slots (D-3),
gap rules (G-61), Rust sessions, any change to the TTL default or to when checkpoints run.

## 12. Revision history

- rev 2: Codex HOLD at `5cc81e9` (PR comment 8109426015). Item 1: SE-4 grace on `CLOCK_BOOTTIME`,
  set before recovery, separate from the wall-clock idle rule; the durability-wait claim removed.
  Item 2: eligibility requires `client_id == 0`, `seq == 0` refused, extractor skips
  `client_id == 0` on every indexing path. Item 3: regression oracle on the new protocol, with a
  multi-request lost-answer case. Codex's owner recommendations: SE-1 yes, SE-2 yes, SE-3 yes,
  SE-4 no as written (yes to one TTL of elapsed grace), SE-5 yes.
- rev 2 also states Duet's D-2 (`5cc81e90` review, commit `8be13ab`): a restart or failover loop shorter
  than one TTL never expires sessions; bounded and accepted as liveness only. Duet's owner
  recommendations: SE-1 yes, SE-2 yes with the OPEN-only marker, SE-3 yes, SE-4 not as written
  (yes to an elapsed-clock grace set before any expiry pass, D-2 stated), SE-5 yes.
