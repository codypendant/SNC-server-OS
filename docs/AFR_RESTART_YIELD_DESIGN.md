# AFR-R-56: a restarted primary discards its standby's newer copy (evidence and design)

- **Status: BUILT in C++ (2026-12-27)** for the reference configuration: owner decisions accepted
  (`docs/handoff/AFR_R56_Owner_Decision.md`), build go BP-1..BP-4 (`docs/handoff/AFR_R56_Build_Go.md`), slices S1-S3
  (#689, #692, #696). As built and operator steps: `docs/REPLICATION.md`, "Restart yield and promotion proof". The
  text below is the design as reviewed.
- **Baseline:** main at `ce9e440` (2026-12-26). File and line citations are to that commit.
- **Labels:** FACT-RUN (run here, output committed), FACT-CODE (read in the code at the baseline), EXT (outside
  source, quoted or paraphrased as marked), INF (inference), HYP (hypothesis, not checked).
- **Relation to AFR-D-02:** this is the replicated half of the newest-flush residual (U-a, U-b) that the AFR-D-02
  build left open (`docs/AFR_D02_END_OF_LOG_DESIGN.md` 5.3, decision D02-2, "rule PY", a direction only). Section
  8 of that design asked for "an end-to-end run of the replicated case 3 ... before PY is designed". Section 2 is that
  run, plus the reverse case (B19) it listed as open.

## 1. Summary

In a sync pair with witnesses (the reference configuration), one lost or zeroed write of the primary's newest flush,
followed by a primary restart faster than `failover_ms`, loses an acknowledged write. The standby that still holds it
is told to reseed. In the reverse direction, a standby that lost its newest flush and is then promoted loses an
acknowledged create. Both are proven below, 3 of 3, with clean controls.

The recommendation (rev 2, after Codex's HOLD at `c8d95eb`) is one design with two halves that only work together.
Each half is a new rule for text that the conditionally frozen R2′ already excludes (P5's silent-loss clause, O4):

- **Y1, restart half ("yield by silence").** A restarted primary reads the witness record and probes every shard's
  standby before it records NOT READY, appends anything, or opens a port.
  - If the standby is ahead and nothing conflicts, the primary exits before serving, and the witnesses promote the
    standby through today's path.
  - A conflict writes a hold file and stops for an operator.
  - An unanswered probe or no witness majority never leads to serving, however long it lasts.
- **R1, reverse half.** A node promotes only on proof held in its current process: a primary of its term brought
  every shard in sync since the process started. The witness sends the decided term with `PROMOTE`, and the node
  checks it, so a standby that restarts between the decision and the request is not promoted. This needs one wire
  field (SNCREPL6, cutover upgrade).

The cost is availability. Correlated restarts, conflicts and an unreachable standby become outages that need an
operator, instead of silent loss.

The fallback with no protocol change (Y0) is to stay NOT READY and leave promotion to an operator. It is also safe
for the restart half, but every such restart becomes a manual outage, and that operator step is the unguarded
`PROMOTE` (AFR-R-13).

## 2. Evidence

Scripts and outputs are in `experiments/afr_restart_yield/`. Each script uses real processes: `tests/test_health.py`'s
`Pair` (two nodes with 2 shards each, durable, sync replication, three replicated witnesses, lease authority).

### 2.1 Restart half: `case3.py` (FACT-RUN, 3 of 3; clean control 1 of 1)

The steps are:
1. Set failover to 20 s, so the restart beats it.
2. Create one account on node 0 and make eight acknowledged deposits of 1. The balance is 1008, READY is on record
   (`state (3, 0, 0, False)`).
3. SIGKILL node 0, zero the newest flush's 4 KiB block in the account stream's newest segment, and restart node 0
   with its own command line.

| | Damaged (3 runs) | Control, no damage |
|---|---|---|
| Roles after restart | node 0 `p`, node 1 `s`, term 0 (unchanged) | same |
| Witness record | `(5, 0, 0, True)`: NOT READY, then a degrade grant, at term 0 | `(5, 0, 0, False)` |
| Node 0 log | `standby shard 0 has records this primary does not past LSN 8 (a primary crash lost them after shipping): reseed it` | nothing |
| One more deposit of 1 on node 0 | acknowledged, balance **1008** (the acknowledged deposit 8 is gone, and its LSN is reused) | balance 1009 |

FACT-CODE, the mechanism:
- Recovery reads the zeroed newest flush as a clean end, because no later frame exists (`storage.cpp:971-983`; the
  residual `test_afr_r33` T30 records).
- The restarted primary keeps its old term. At start it records NOT READY ("this primary started",
  `snc_server.cpp:1979-1991`).
- Its sender finds the standby ahead and calls it diverged (`replication.cpp:463-466`). It then closes the link "so a
  sync primary times out and degrades" (`replication.cpp:600-602`).
- The witnesses grant running alone, and the primary acknowledges new writes over the lost LSN.
- Nothing on either side tells acknowledged records apart from unacknowledged ones (section 3).

### 2.2 Reverse half: `reverse.py` (FACT-RUN, 3 of 3; clean control 1 of 1). B19 is PROVEN

The steps are:
1. Create one account, make eight acknowledged deposits, then one acknowledged CREATE, which is the last write.
2. SIGKILL node 0. It stays down.
3. SIGKILL node 1, zero its newest flush block, and restart it as a standby. The witnesses promote it to term 1
   (`state (4, 1, 1, True)`).

| | Damaged (3 runs) | Control |
|---|---|---|
| Promoted | yes, term 1 | yes, term 1 |
| Balance on node 1 | 1008 | 1008 |
| Last acknowledged CREATE on node 1 | **`E_NOT_FOUND`** (status 1): the acknowledged object is gone | present |
| 200 further creates on node 1 | 200 of 200 status 0 (OK) in each run | 200 of 200 OK |
| The lost ID minted again by those creates | no | no |

- **Loss: PROVEN.** READY was on record when node 0 died. Nothing records NOT READY when a standby restarts, so P2
  holds and the witnesses promote a standby that lost an acknowledged write (FACT-CODE: the witness checks STATUS
  `role s` and the term, `snc_witness.cpp:1085-1100`; it compares no LSNs).
- **ID reuse: not shown on this path.** The promotion takes a fresh lease block from the witnesses (`engine.cpp`
  `Engine::promote` step 0), so the lost ID is not minted again in 200 successful creates (FACT-RUN; rev 2 counts every create's status, after Codex noted that rev 1 counted attempts). AFR-R-34's
  acknowledged-ID rows that need a reissued block are not reached here. That is UNRESOLVED for other paths, not
  disproven.

### 2.3 Can a process kill alone leave the standby ahead (B16)? `b16_rate.py` (exploratory)

SIGKILL the primary after 2 s of an all-write `net_bench` load (2 threads, depth 16), with no storage fault, then
restart it. In 10 runs the standby was never ahead (FACT-RUN, 0 of 10).

- **What this shows:** 0 of 10 is an observation, not a bound. It does not show that a process kill cannot reach B16.
- **Why a kill rarely reaches it, INF:** since AFR-R-49 a start waits for the dead process's ring files (flock), so
  writes already issued complete after a SIGKILL.
- **No kill mechanism is established, FACT-CODE (rev 3, after Codex):** `WalStream::start_flush` calls `on_flush`
  before `sri_write` (`storage.cpp:1270`, `:1303`), but `Sender::on_flush` only queues the chunk
  (`replication.cpp:336-371`); the send happens later, in `Sender::poll`. That order alone does not put the send
  before the local write is issued. A B16 path under a process kill is therefore UNPROVEN, not shown and not
  excluded.
- **A host crash or power loss** after the send but before the local write is durable can reach B16 (INF). That is not measured either;
  it needs a host-level crash rig (the R640, or dm-log-writes on the hosted durability job).
- None of this changes the design: every option treats "standby ahead" as "may hold acknowledged writes" (section 3).

## 3. Can "ahead by acknowledged records" be told apart from "ahead by unacknowledged records"?

**No, with today's wire and storage (FACT-CODE).**
- `Hello` and `HelloAck` carry `next_lsn` and the tail CRC (`replication.h:42-58`). `RecordsHeader` carries only the
  LSN range (`:60-65`). No message carries the primary's acknowledged boundary.
- The primary queues a flush for its standby before it issues its own write (`storage.cpp:1270`, `:1303`); the send
  follows later (2.3). If the send then completes before the local write is durable, a standby can legitimately hold
  records the primary never made durable, and so never acknowledged. Those are B16.
- The primary's only local evidence of what it acknowledged is its own WAL. The fault under study destroys exactly
  that.

**A wire change would narrow it, but not close it (INF):**
- The primary could piggyback its acknowledged LSN on each frame, as Raft's `leaderCommit` does. The standby would
  then know that every record at or below the last value it received was acknowledged.
- Records above that value stay ambiguous for one round trip.
- So this would turn some yields into certain ones, without removing any yield the rule needs.
- It costs a wire version (SNCREPL6) and a cutover upgrade, and it changes no safety outcome. Not recommended now
  (decision 6).

**So every option below treats "standby ahead" as "may hold acknowledged writes".** The price is paid in B16 cases.

## 4. Prior art: a restarted leader whose follower is ahead

The ideas below are taken as ideas only. No system is adopted.

| System | What it does | Source | Label |
|---|---|---|---|
| Viewstamped Replication | A replica that restarts sets its status to recovering and "does not participate in either the request processing protocol or the view change protocol" until "it has a state at least as recent as when it failed". It learns that state from f+1 replicas, including the primary of the latest view. The paper's reason: "if it forgets that it prepared some operation, this operation might then be known to fewer than a quorum" | Liskov and Cowling, *Viewstamped Replication Revisited*, MIT-CSAIL-TR-2012-021, section 4.3, p. 6 (https://www.cs.princeton.edu/courses/archive/fall19/cos418/papers/vr-revisited.pdf) | EXT (quoted via a fetch tool, not byte-verified) |
| Kafka, KIP-966 (eligible leader replicas) | The paper's problem: the last ISR replica has an unclean shutdown, loses committed data, is re-elected on restart, followers truncate, and "the data is lost globally". The fix: the broker reports its previous broker epoch from the clean-shutdown file; after an unclean shutdown the controller removes it from the ISR and the ELR before it registers | https://cwiki.apache.org/confluence/spaces/KAFKA/pages/263426970/KIP-966+Eligible+Leader+Replicas | EXT, paraphrased through a fetch tool (no verbatim quote came back) |
| Kafka leader epochs (KIP-101, KIP-279) | A restarted broker comes back as a follower. It truncates to the end offset the leader reports for its epoch, never the other way round. Leadership is decided by the controller, not resumed by the restarted broker | `docs/prior_art/POSTGRES_LMDB_KAFKA_RAFT.md` 3b (Kafka 3.8.0 source, KIP text) | EXT, already in the repository |
| Raft | Servers restart as followers. A leader is elected only with votes from servers whose logs are no more up to date than its own (election restriction). The dissertation: "If a server loses any of its persistent state, it cannot safely rejoin the cluster with its prior identity" | `docs/prior_art/POSTGRES_LMDB_KAFKA_RAFT.md` 4 (dissertation `ongardie/dissertation` `0c10ea1b`) | EXT, already in the repository |
| CTRL (protocol-aware recovery) | The last log entry cannot be judged locally ("we cannot determine whether it was a crash or a corruption"). It is handed to distributed recovery, which repairs it from a copy that has it ("have"), or discards it only on a majority "dontHave" | Alagappan et al., FAST '18, sections 3.3.3-3.4; `docs/AFR_001_DURABILITY_CONTRACT.md` 8.1 | EXT, already in the repository |

**What SNC takes from these (INF):**
- **(a) A restarted leader does not resume leadership on its own say.** It re-earns it from a decider (Raft,
  Kafka), or first learns state from peers (VR). Today's C++ resumes its old term, which R2′'s R6.0 already forbids
  ("a restarted primary never serves its old term again", `docs/AFR_001_R2_AND_SINGLE_COPY.md` 4.2). Y1 applies that
  rule to the case where it loses data.
- **(b) When a peer may hold the newer copy, the copy wins over the restarted node's own end.** That is CTRL's
  "have", and Kafka's truncation runs only toward the leader. Y1's yield is this rule, with the witnesses as the
  decider.
- **(c) A node that restarted is not a candidate until it is proven again.** That is VR's recovering status and
  KIP-966's removal from the ELR. R1 applies it to a restarted standby.
- **(d) None of the four tells a lost acknowledged tail from a never-acknowledged one locally.** Each pays with
  availability or extra messages. This agrees with section 3.

## 5. Options for the restart half

Rev 2 answers Codex's HOLD at `c8d95eb` (PR #674 comment 8084429607). Rev 3 answers the HOLD at `38b159a0` (comment 8084566992): the hold transition, the linear read, the exact proof marker and the final guard. Y1 no longer stands alone: it is safe only
together with R1 (section 6), because a yield hands the group to whoever the witnesses promote, and only R1 makes
that a proven copy. Y1 no longer continues after a timeout, and it fails closed on conflicting or partial evidence.

### Y1: yield by silence, with R1 (recommended)

At start, a node that was primary of a group with witnesses and `--replica-of` does the following before anything
it does today after recovery: before it records NOT READY, before `finish_recovery` creates the WAL or
`apply_reseal()` appends (`shard.cpp:2005-2026`), and before the admin and client ports open.

0. **`ha-hold` present:** refuse to start, before anything else, naming the file. Only an operator removes it.
1. **Read the group record linearizably.** It must finish any value already chosen but announced to nobody, as the
   witness does before READY (`snc_witness.cpp:504-510`, `read_linear`). FACT-CODE: today's `READ ha/<g>` returns one
   acceptor's learned value (`paxos.h:141-145`), so the build adds a linear read of `ha/<g>`.
   - No majority answers: exit with a distinct status. Never serve. The supervisor retries.
   - The record names another node, or a later term: exit and require `--rejoin` (R6.0). Never serve.
   - The record is degraded at this node's term: a stale NOT READY can produce this record after a READY, so the
     record alone proves nothing. The build plan's rule applies (`docs/AFR_RESTART_YIELD_BUILD_PLAN.md` 3.1-3.2,
     after Codex's HOLDs on #683): the probe always runs and an unanswered probe waits, as for
     READY; a standby gone for good needs the operator's `--resume-single-copy`.
   - The record is READY at this node's term naming it primary: go to step 2.
2. **Probe every shard's standby** with `Hello` and read the `HelloAck` (`next_lsn`, `last_crc`, and the history
   refusal of AFR-R-33), then close. The probe ships nothing.
3. **Classify each shard** (FACT-CODE for what the probe can see: the primary can check the standby's tail CRC only
   when that tail is at or below its own end).
   - **behind or equal:** the standby's `next_lsn` is at most the primary's, and its tail CRC matches the primary's
     record at that LSN.
   - **ahead:** the standby's `next_lsn` is above the primary's. Its records past the primary's end cannot be checked
     from here.
   - **conflict:** the history is refused, or a comparable tail CRC differs.
   - **unanswered:** no `HelloAck` on that shard.
4. **Decide, over all shards:**
   - **Every shard behind or equal:** continue as today. With one fault, records the primary holds past the standby's end
     were never acknowledged, because READY means acknowledgement needed the standby. A behind standby that itself
     lost an acknowledged flush is a second fault (section 7), and this rule does not catch it.
   - **No conflict, no unanswered shard, and at least one shard ahead:** **yield.** Exit with a named message
     ("standby ahead on shard s at LSN n: yielding to it") and a distinct status. The witnesses see the primary silent
     while READY is on record and promote the standby through today's path, now gated by R1. That the standby holds
     every acknowledged write on the other shards rests on READY and R1's proof, not on this probe (INF).
   - **Any conflict:** **hold**, in this order (rev 3, after Codex):
     1. Write `ha-hold` (naming the shard, both ends and both CRCs), fsync it, and fsync the data directory. On any
        error, exit without serving and without step 2.
     2. Propose NOT READY at this node's term on a linear base, so that a promotion chosen but not yet announced is
        seen.
     3. Exit. Every later start refuses at step 0 until an operator removes `ha-hold`.
     - **NOT READY chosen:** the witnesses stop promoting, and nothing serves. Outage until an operator acts.
     - **Lost reply, or a crash after step 1:** `ha-hold` is durable, so the restart refuses at step 0, whatever
       the witnesses chose. A conflict cannot be forgotten.
     - **Crash or error before step 1 is durable:** nothing was sent. The restart probes again and finds the same
       conflict, or a promotion.
     - **A promotion won first, or wins concurrently:** NOT READY is refused against the later term. The standby
       serves, promoted only on R1's proof, and this node stays held. Local state cannot stop the peer, so in a
       conflict the outcome is "the proven standby serves, or nothing serves". It is never "the unproven primary
       serves".
   - **Any unanswered shard, and no conflict:** do not serve. Exit with a distinct status, and retry from step 1.
     There is no timeout to serving (decision 3). An unanswered probe may be a slow standby start, and it proves
     nothing about durability.
5. **Supervisor retries** repeat from step 1. An **ahead** result therefore never becomes permission to serve:
   - The next try either finds the standby ahead again (yield again), unanswered (wait), or the record moved to a new
     term (exit, `--rejoin`).
   - Only a later **behind or equal** answer on every shard lets the node continue. That needs a standby that no
     longer holds records past the primary's end, which happens only if the standby was reseeded or lost them
     (two faults, section 7).
   - A **conflict** writes `ha-hold`, so no retry passes it.

**The joint case (Y1 yields, R1 blocks).** The primary restarts with its newest flush lost, and the standby has also
restarted since it was last proven. The primary yields, and R1 refuses to promote the unproven standby. The group is
then unavailable until an operator acts. This is fail closed by design: neither copy is proven to hold every
acknowledged write. It is the price of correlated restarts, for example both hosts losing power together.

**What Y1 touches:**

| Area | Change |
|---|---|
| R2′ | New protocol text for the excluded P5/4.2 silent-loss clause (O4); it applies R6.0 to the "standby ahead" case. Frozen rules 1-5, P1-P7 and S1-S5 are unchanged. Needs cody's yes |
| Witness state machine | no new state: promotion by silence, P2 READY, gated by R1. Witness code: a linear read of `ha/<g>` for step 1, and NOT READY on a linear base for the hold |
| Wire | none: `Hello`/`HelloAck` as today. INF, to be shown in the build: a probe that closes right after `HelloAck` leaves the standby as a normal disconnect does (no NOT READY, no grant) |
| Storage format | none. `ha-hold` is a new operator-facing file in the data directory, outside the WAL, superblock and checkpoint formats |
| Engines | C++ only (`Engine::start` order, `snc_server.cpp` start). Rust has no replication |

**Cost:**
- Every restart that finds the standby ahead becomes a failover: `failover_ms` plus the promotion, which was 0.6 s
  here, plus a reseed of the old primary. B16 cases pay this too, because they cannot be told apart (section 3).
- A primary restart while its in-sync standby is unreachable waits for the standby, instead of resuming alone. It
  becomes an outage if the standby never returns, until an operator acts. The group was READY, so the standby is the
  only other copy of the newest acknowledged writes.
- A conflict is an outage until an operator acts.
- The joint case above is an outage until an operator acts.
- Every primary restart in a READY pair adds one probe round trip.
- Restarts where every shard is behind or equal are unchanged.

### Y0: stay NOT READY (fallback, no protocol change)

At the point where the sender today marks the standby lost and degrades (`replication.cpp:463-466`, `:600-602`),
a primary that has not yet been READY since its start latches "standby ahead".
- It keeps the degrade gate closed, so it never runs alone.
- It refuses writes, and logs "promote the standby; do not reseed it".
- An operator promotes the standby.

**What Y0 touches:** C++ only (sender and degrade gate). No change to R2′ text, the witness, the wire or the storage
format. It is a G-48 availability residual, not new protocol text.

**Cost:**
- Every standby-ahead restart, B16 included, is an outage until an operator acts. The witnesses cannot help,
  because the start already recorded NOT READY.
- The operator's tool is the unguarded `PROMOTE` (AFR-R-13), with no proof that the standby is right.
- An operator who reseeds the standby by habit, as the message says today, still loses the data.

### Comparison

| | Y1 + R1 | Y0 | Today |
|---|---|---|---|
| Acknowledged write lost in section 2.1 | no | no | **yes** |
| B16 restart (standby ahead, nothing lost) | automatic failover | outage until operator | resumes, and discards unacknowledged records (allowed) |
| Standby unreachable at restart | waits; outage if it never returns | resumes after the sender gives up, as today | resumes |
| Conflicting copies | hold until operator | as today | resumes, standby told to reseed |
| Both nodes restarted, primary lost its newest flush | outage until operator | outage until operator | resumes, may lose |
| Protocol text | new text for O4 and P6 | none | — |
| Code | start order, probe, hold file; R1 (section 6) | sender latch, gate | — |

## 6. The reverse half

### R1: a node promotes only on proof held in its current process (recommended)

Rev 1 put the proof only in the witness's proposal. Codex showed that this is not enough (FACT-CODE, checked here):
- The witness checks eligibility by STATUS (`snc_witness.cpp:1090`), then decides the term (`:1094-1106`).
- Once a promotion is decided, the witness keeps sending `PROMOTE` while the node reports `role s` at the old term
  and the same UUID (`:1066-1077`). It never asks for proof again.
- The node accepts a bare `PROMOTE` whenever it is a standby (`snc_server.cpp:1773-1777`).
- So a standby that was proven, then restarts with its newest flush lost after STATUS or after the decision but
  before `PROMOTE`, is promoted by the retry. A proposal-time bit cannot cover that window.

**Rev 2: the receiving node enforces the proof, for every promotion.**
- **Proof (rev 3, after Codex).** A standby process holds `proven = (term, set of shards)` in memory only. It is
  cleared at process start, never read from disk, and cleared if the node's term changes.
  - The marker is per shard. The primary sends it on a link only while that shard's sync readiness predicate holds
    for the current link: live, not catching up from disk, not regressed, not degraded or blocked, and the link's
    acknowledged LSN at or above the primary's durable LSN (`Shard::repl_summary`, `shard.cpp:2945-2960`).
  - It is not `in_sync`. `Shard::poll` sets `in_sync` before the sender polls (`shard.cpp:2427`), and a regressed
    link becomes LIVE and pings ahead of data (`replication.cpp:553-570`, `:663`). Neither shows that the standby
    holds the primary's durable records.
  - FACT-CODE: today the standby cannot see that predicate, so the marker is one SNCREPL5 field or control frame.
    That is a wire change (SNCREPL6) with a cutover upgrade.
  - `proven` survives the loss of the link to the primary, because the standby keeps every record it acknowledged.
    Only a process restart or a term change clears it. Y1's probe neither clears nor sets it (Duet N-1).
  - An idle, caught-up link satisfies the predicate after the handshake verifies the standby's tail, so idle pairs
    are proven too (to be tested).
- **Promotion request.** The witness sends `PROMOTE <term> <uuid>`, where `term` is the decided term. The node
  promotes only if it is a standby, `uuid` is its own, `term` is its term plus one, and `proven` holds at its
  current term. Otherwise it answers `NO unproven` and stays a standby. Retries carry the same arguments, so a
  standby that restarted between the decision and a retry refuses it.
- **Witness.** It also proposes only for a standby whose STATUS reports `proven=1`. This is now an early filter;
  the node's check is the guard.
- **The final guard is where promotion executes.** Today the admin handler only raises SIGUSR1, and the main loop
  calls `eng.promote()` on any SIGUSR1 (`snc_server.cpp:1773-1777`, `:1909-1915`), so a signal sent from outside
  bypasses any admin check. In R1 the check runs in the promotion path itself, just before `eng.promote()`. The
  admin handler only records which request (`term`, `uuid`, or FORCE) it accepted. A SIGUSR1 without an accepted
  request is ignored and logged.
- **`--rejoin`** moves the directory aside and starts a fresh standby. It starts with `proven` empty, like any start,
  and is promotable only after a primary of its term proves every shard.
- **Operator promotion.** A bare `PROMOTE` is refused. `PROMOTE FORCE <term>` promotes without proof, logged as
  possible loss (G-35), and only on the node the witness record names at `<term>` (the node checks this with the
  linear read). FORCE cannot change which node the witnesses named. Choosing the other node needs a new witness
  decision, which is not designed (HYP). This also narrows AFR-R-13.

**A promotion that is decided, but whose node now lacks proof.** The record names node `o` at term `T+1`, degraded,
and node `o` refuses `PROMOTE`. The defined outcome:
- The group has no serving primary. The old primary, if it returns, finds a later term on record and exits (Y1 step
  1). Nothing serves an unproven copy.
- The witness keeps asking, and logs "decided promotion refused: standby unproven" once per term.
- Recovery is the operator's: inspect both copies, then `PROMOTE FORCE` on the named node, accepting possible loss, or restore. FORCE
  needs this decision; a standby ahead of a degraded primary with no decision for it is held for offline recovery
  or restore (build plan 3.2). No
  automatic recovery from this state is proposed. A witness that re-decides toward the other node would be new
  witness-state text (HYP, not designed).

**A lost first promotion reply.** The node promoted, and the reply was lost. The retry reaches a node that is now
`role p` at `T+1`. It answers `NO not a standby`, and the witness's next STATUS sees the promotion (`:1047`), as
today. If the node also restarted, it is a restarted primary, and Y1 applies.

**What R1 touches:**

| Area | Change |
|---|---|
| R2′ | New text for P6 (proof at the promoting node, not only at proposal), plus the excluded P5 clause (O4). Needs cody's yes |
| Witness | `PROMOTE <term> <uuid>`, one eligibility check, one log line, a linear read of `ha/<g>` (shared with Y1). No witness state-format change |
| Wire | one SNCREPL5 field (in-sync marker), so SNCREPL6 and a cutover upgrade. Admin protocol: `PROMOTE` gains arguments; bare `PROMOTE` is refused; `PROMOTE FORCE` is added |
| Storage format | none |
| Engines | C++ only |

**Upgrade (mixed builds fail closed, INF to be tested):**
- A new node with an old witness: bare `PROMOTE` is refused, so there is no automatic failover until the witnesses
  are upgraded.
- An old node with a new witness: `PROMOTE <term> <uuid>` is "NO unknown request" (`snc_server.cpp:1778`), so there
  is no automatic failover.
- Either way the safe direction holds. The upgrade is a cutover, as for the primary lease.

**Cost:**
- If the primary dies while a restarted standby is not yet proven again, there is no automatic failover. The window
  is the standby's restart plus its catch-up.
- A cleanly stopped standby is blocked too. A clean-shutdown marker, KIP-966's signal, does not help: under FM-3 a
  write can be lost without any crash, so a clean stop proves nothing about the newest flush (INF).
- A wire version and a cutover upgrade.

**R0: no change.** This leaves the loss in 2.2 as a documented residual of P5's excluded clause.

### Tests the build must carry (from Codex's HOLD)

- Restart windows: the standby restarts with its newest flush lost (a) after the witness's STATUS and before the
  decision, and (b) after the decision and before `PROMOTE`. It must not be promoted in either window.
- Missing proof on upgrade: an old-build witness or node in either direction gives no promotion.
- Lost first promotion reply: drop the first `PROMOTE` reply; exactly one promotion, no double term.
- Y1 hold transition: crash before `ha-hold` is durable, after it and before NOT READY, after NOT READY is chosen with the reply lost, and a promotion chosen concurrently with the NOT READY proposal. In every case the old primary never serves, and the outcome is the proven standby or nothing.
- R1 marker: a regressed standby restart with pings delivered, data held back and the primary then lost gives no promotion; an idle caught-up link is proven; a SIGUSR1 sent without an accepted request does not promote; `--rejoin` gives an unproven standby; FORCE on a node the record does not name is refused.
- Y1: conflict writes `ha-hold` and refuses later starts; an unanswered probe never serves after any time; ahead,
  then unanswered on retry, never serves; no witness majority never serves; the joint case gives no promotion and no
  serving.
- `case3.py` and `reverse.py` as regressions (exit status and diagnostic checked).
- Mutants: drop the probe; compare `>=` instead of `>`; ignore the CRC; record NOT READY before the probe; treat an
  unanswered shard as behind; witness ignores `proven`; link loss or Y1's probe clears or sets `proven`; node accepts `PROMOTE` without `proven`; marker sent on `in_sync` instead of the readiness predicate; promotion path skips the guard on SIGUSR1; NOT READY sent before `ha-hold` is durable; step 1 uses the plain `READ`; retry without
  the term argument.

## 7. What this does not cover

- **A degraded group (single copy):** this is D02-3. K2 failed gate 3 (#632). It stays UNRESOLVED.
- **Restarts where the ends are equal:** they still resume the old term. That is an R6.0 nonconformance with no loss
  observed. It is recorded, not fixed here; the 4.2 re-promotion candidate is the place for it.
- **Equal history and matching tail over a different prefix (AFR-R-03, #672).** The probe compares only the
  history ID and one tail CRC, as `Sender::position_at` does (`replication.cpp:458-486`). A copy whose earlier
  records differ, after an earlier newest-flush loss whose LSNs were reused, passes as "behind or equal". Y1 and R1
  stop new reuse in the reference configuration, so such a prefix can only come from history before the build, from
  a degraded group, or from two faults (INF). It stays UNPROVEN, under D02-2.
- **A running standby that silently loses its newest flush (Duet N-1 on #683, INF).** Under FM-3 a write the device
  acknowledged can be lost without any restart. The standby then stays `proven`, can be promoted, and the loss shows
  only at its next restart, when it is the sole copy. R1 keys on process restarts and does not see it. That case stays
  under D02-3 (single-copy detection).
- **Two faults at once:** a lost newest flush on both nodes, or on both sides of a promotion.
- **Mixed shards rest on the standby's own newest flush (Duet N-2).** Y1 yields when some shards are ahead and the
  others behind or equal. That is safe only if the standby did not also lose its own newest flush on a shard where
  the primary is ahead. If it did, that is two faults (above), and R1 does not catch it, because the standby did
  not restart.
- **B16 after host crashes** (not measured) **and under process kills** (no mechanism established, 2.3).

## 8. Owner decisions for cody

Codex and Duet give a recommendation on each item before it reaches cody (review queue). Rev 2 changed decisions 2,
3, 4 and 6 after Codex's HOLD; rev 3 keeps them and closes the rules Codex listed at `38b159a0`.

1. **Record AFR-R-56 as a DEFECT, with this evidence.** A yes commits to the register row and the experiment
   directory as evidence, nothing more. It is independent of the fix. **Recommended: yes.**
2. **The restart half: Y1 with R1, Y0, or neither.** Y1 commits to new protocol text for O4 (R6.0 applied to
   "standby ahead"), fail-closed handling of conflicts (a durable `ha-hold` before NOT READY), partial probes and no witness majority, a linear read of the group record,
   and one C++ build slice. It is offered only together with R1. Y0 commits to a C++ slice with no protocol text and
   accepts manual outages through an unguarded `PROMOTE`. **Recommended: Y1 with R1, as rev 3 specifies it.**
3. **A standby that does not answer at restart: wait, and never serve on a timeout.** A yes means a primary that
   restarts while its in-sync standby is unreachable stays down until the standby answers or an operator acts. The
   alternative, continuing after `failover_ms`, lets a missed probe (perhaps only a slow standby start) become
   permission to serve over a lost acknowledged write. **Recommended: yes (changed from rev 1, after Codex).**
4. **The reverse half: R1 as rev 3 specifies it, or R0.** R1 commits to new P6 text, proof held by the promoting
   node in its current process, a per-shard marker sent only under the sync readiness predicate, a guard where promotion executes,
   `PROMOTE <term> <uuid>` with bare `PROMOTE` refused and `PROMOTE FORCE` limited to the named node, one
   wire field (SNCREPL6, cutover upgrade), a defined fail-closed outcome for a decided but unproven promotion, and no
   automatic failover inside the window after a standby restart. **Recommended: R1.**
5. **No acknowledged-LSN field on the wire now.** R1 bumps the wire anyway, so this field would cost little extra.
   It still leaves the newest acknowledgement ambiguous for one round trip (section 3), so it changes no safety
   outcome. A yes accepts that B16 cases fail over (Y1) or stop (Y0). **Recommended: yes.**
6. **Build go: not yet.** The combined transition rules of Y1 and R1, and the test schedule in section 6, get one
   more Codex and Duet review first. The build go then comes back to cody as its own question. A yes here only
   accepts that order. **Recommended: yes (changed from rev 1, after Codex).**
