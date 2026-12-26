# AFR-R-56: a restarted primary discards its standby's newer copy (evidence and design)

- **Status: PROPOSED.** Evidence and design only. No engine code. Nothing here is built until cody says yes to the
  owner decisions in section 8, after Codex and Duet give a recommendation on each.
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

The recommendation is two small C++ slices, each a new rule for text that the conditionally frozen R2′ already
excludes (P5's silent-loss clause, O4):

- **Y1, restart half ("yield by silence").** A restarted primary compares its log end with its standby's before it
  records NOT READY, appends anything, or opens a port. If the standby is ahead, it exits before serving. The
  witnesses then promote the standby through today's path, because READY is still on record. No wire, witness or
  storage-format change.
- **R1, reverse half.** A standby that has restarted cannot be promoted until a primary of its term proves it in sync
  again. This adds one STATUS field and one witness eligibility check. No wire or storage-format change.

The fallback with no protocol change (Y0) is to stay NOT READY and leave promotion to an operator. It is also safe,
but every such restart becomes a manual outage, and that operator step is the unguarded `PROMOTE` (AFR-R-13).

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
| Its ID minted again in 200 creates | no | no |

- **Loss: PROVEN.** READY was on record when node 0 died. Nothing records NOT READY when a standby restarts, so P2
  holds and the witnesses promote a standby that lost an acknowledged write (FACT-CODE: the witness checks STATUS
  `role s` and the term, `snc_witness.cpp:1085-1100`; it compares no LSNs).
- **ID reuse: not shown on this path.** The promotion takes a fresh lease block from the witnesses (`engine.cpp`
  `Engine::promote` step 0), so the lost ID is not minted again in 200 creates (FACT-RUN). AFR-R-34's
  acknowledged-ID rows that need a reissued block are not reached here. That is UNRESOLVED for other paths, not
  disproven.

### 2.3 Can a process kill alone leave the standby ahead (B16)? `b16_rate.py` (exploratory)

SIGKILL the primary after 2 s of an all-write `net_bench` load (2 threads, depth 16), with no storage fault, then
restart it. In 10 runs the standby was never ahead (FACT-RUN, 0 of 10).

- **Why, INF:** the primary ships a flush before its own write is issued (`storage.cpp:1270` before `:1303`). A
  SIGKILL, though, does not cancel writes already issued: since AFR-R-49 a start waits for the dead process's ring
  files (flock), and those writes complete.
- **What reaches B16:** a host crash or power loss between the ship and the local write. A process kill does not.
  That case is not measured; it needs a host-level crash rig (the R640, or dm-log-writes on the hosted durability
  job). This is UNRESOLVED.

## 3. Can "ahead by acknowledged records" be told apart from "ahead by unacknowledged records"?

**No, with today's wire and storage (FACT-CODE).**
- `Hello` and `HelloAck` carry `next_lsn` and the tail CRC (`replication.h:42-58`). `RecordsHeader` carries only the
  LSN range (`:60-65`). No message carries the primary's acknowledged boundary.
- The primary ships before its own write (`storage.cpp:1270`). A standby can therefore legitimately hold records the
  primary never made durable, and so never acknowledged. Those are B16.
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

### Y1: yield by silence (recommended)

At start, a node that was primary of a group with witnesses and `--replica-of` does the following, before anything
it does today after recovery:

1. It reads the group record from a witness majority (`READ ha/<g>`, as the tests do). If the record is not READY
   at this node's term naming it primary, it continues as today. A degraded group is a single copy (D02-3).
2. It sends each shard's standby a `Hello` and reads the `HelloAck` (`next_lsn`, `last_crc`), then closes. This is
   a probe. It ships nothing.
3. A shard is **ahead** if the standby's `next_lsn` is greater than the primary's, or if the standby's tail CRC
   differs from the primary's record at that LSN.
4. **If any shard is ahead:** the node exits with a named message ("standby ahead at LSN n: yielding to it") and a
   distinct exit status. It does so before recording NOT READY, before `finish_recovery` creates the WAL or
   `apply_reseal()` appends (`shard.cpp:2005-2026`), and before the admin and client ports open.
   - The witnesses see the primary silent while READY is on record, so they promote the standby through today's
     path (P1-P7).
   - A supervisor restart repeats steps 1-4 and exits again until the term is replaced.
   - Once the term is replaced, `--rejoin` moves the directory aside (`DIR.stale-TIME`, `snc_server.cpp:115-121`)
     and reseeds it as the new primary's standby.
5. **If no shard is ahead:** it continues as today.
6. **If the standby does not answer within `failover_ms`:** it continues as today. Losing the newest flush and an
   unreachable standby together are two faults, outside the one-media-fault budget. This is a stated residual
   (decision 3).

**What Y1 touches:**

| Area | Change |
|---|---|
| R2′ | New protocol text for the excluded P5/4.2 silent-loss clause (O4); it applies R6.0 to the "standby ahead" case. Frozen rules 1-5, P1-P7 and S1-S5 are unchanged. Needs cody's yes |
| Witness state machine | none: promotion by silence, P2 READY |
| Wire | none: `Hello`/`HelloAck` as today. INF, to be shown in the build: a probe that closes right after `HelloAck` leaves the standby as a normal disconnect does (no NOT READY, no grant) |
| Storage format | none |
| Engines | C++ only (`Engine::start` order, `snc_server.cpp` start). Rust has no replication |

**Cost:**
- Every restart that finds the standby ahead becomes a failover: `failover_ms` plus the promotion, which was 0.6 s
  here, plus a reseed of the old primary. B16 cases pay this too, because they cannot be told apart.
- B16 is not reachable by a process kill (section 2.3). Its frequency after host crashes is unmeasured.
- Every primary restart in a READY pair adds one probe round trip.
- Restarts where the standby is not ahead are unchanged.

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
- The operator's tool is the unguarded `PROMOTE` (AFR-R-13).
- An operator who reseeds the standby by habit, as the message says today, still loses the data.

### Comparison

| | Y1 | Y0 | Today |
|---|---|---|---|
| Acknowledged write lost in section 2.1 | no | no | **yes** |
| B16 restart (standby ahead, nothing lost) | automatic failover | outage until operator | resumes, and discards unacknowledged records (allowed) |
| Standby unreachable at restart | as today (two-fault residual) | as today | resumes |
| Protocol text | new text for O4 | none | — |
| Code | start order, probe | sender latch, gate | — |

## 6. The reverse half

### R1: a restarted standby is not promotable until proven again (recommended)

- A standby's STATUS gains `proven=0|1`. It is 0 from process start until a primary of the standby's current term
  has completed a handshake and the link has reached in-sync (the point at which the primary may send SYNCED).
  It is never set from disk.
- A witness proposes a promotion only for a standby reporting `proven=1`, beside today's `role s` and term checks
  (`snc_witness.cpp:1090-1100`). This is P6's attestation with one more fact.

**What R1 touches:**

| Area | Change |
|---|---|
| R2′ | New text for P6, plus the excluded P5 clause (O4); needs cody's yes |
| Witness | one eligibility check, no state-format change. A witness built before R1 ignores the field and keeps today's behavior, so R1 holds only when every witness is upgraded (the same rule as PE-3) |
| Wire | none (STATUS is the admin text protocol; adding a field is a management-surface change) |
| Storage format | none |
| Engines | C++ only |

**Cost:**
- If the primary dies while a restarted standby is not yet proven again, there is no automatic failover. An operator
  must promote, accepting possible loss (G-35).
- The window is the standby's restart plus its catch-up.
- A cleanly stopped standby is blocked too. A clean-shutdown marker, KIP-966's signal, does not help: under FM-3 a
  write can be lost without any crash, so a clean stop proves nothing about the newest flush (INF).

**R0: no change.** This leaves the loss in 2.2 as a documented residual of P5's excluded clause.

## 7. What this does not cover

- **A degraded group (single copy):** this is D02-3. K2 failed gate 3 (#632). It stays UNRESOLVED.
- **Restarts where the ends are equal:** they still resume the old term. That is an R6.0 nonconformance with no loss
  observed. It is recorded, not fixed here; the 4.2 re-promotion candidate is the place for it.
- **Two faults at once:** a lost newest flush on both nodes, or a primary-side loss with an unreachable standby.
- **Divergent histories with records on both sides:** the history ID (AFR-R-33) refuses those today. Y1 yields only
  on "standby ahead or tail mismatch" within one history.
- **B16 frequency after host crashes:** not measured (2.3).

## 8. Owner decisions for cody

Codex and Duet give a recommendation on each item before it reaches cody (review queue).

1. **Record AFR-R-56 as a DEFECT, with this evidence.** A yes commits to the register row and the experiment
   directory as evidence, nothing more. **Recommended: yes.**
2. **The restart half: Y1 (yield by silence), Y0 (stay NOT READY) or neither.** Y1 commits to new protocol text for
   O4 (R6.0 applied to "standby ahead") and one C++ build slice. Y0 commits to a C++ slice with no protocol text and
   accepts manual outages. **Recommended: Y1.**
3. **A standby that does not answer at restart: continue as today after `failover_ms`.** A yes accepts "lost newest
   flush plus unreachable standby" as a stated two-fault residual. The alternative, waiting without limit, turns
   every standby outage plus primary restart into a full outage. **Recommended: yes.**
4. **The reverse half: R1 (a restarted standby is not promotable until proven again) or R0.** R1 commits to new P6
   text, a STATUS field and a witness check, C++ only, and accepts no automatic failover inside the window after a
   standby restart. **Recommended: R1.**
5. **No acknowledged-LSN field on the wire now.** A yes keeps SNCREPL5 and accepts that B16 cases fail over (Y1) or
   stop (Y0). **Recommended: yes.** It narrows the problem without closing it, and costs a cutover.
6. **Build go.** One C++ PR per half. `case3.py` and `reverse.py` become regression tests (exit status and diagnostic
   checked). Mutants: drop the probe; compare `>=` instead of `>`; ignore the CRC; record NOT READY before the probe;
   witness ignores `proven`. Each PR needs Codex and Duet at the exact head, then cody's merge tap. A yes commits to
   building only what decisions 2 and 4 chose. **Recommended: yes, after 1-5.**
