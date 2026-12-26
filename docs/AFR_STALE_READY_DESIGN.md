# Stale READY after a pair leaves its witnesses (design, PROPOSED)

Status: PROPOSED, docs only, rev 3. Nothing here is built or authorized. Source:
Duet's F-1 on PR 671 (PL-6), residual listed in docs/REPLICATION.md
"Primary lease", "Not covered".

## 1. The gap

FACT-RUN (PR 671, 2/2 async and sync, operator step 1/1):

1. A pair runs with `--witness`; the primary proves its standby in sync and
   the witnesses record READY.
2. The pair is restarted without `--witness`, with `--leases` and
   `--accept-acked-write-loss`. The witnesses keep running, configured with
   the pair (`--primary`/`--standby` or `--group`), READY still on record.
3. The primary continues without its standby (async, or a sync timeout) and
   acknowledges set B, which the standby lacks.
4. The primary dies. The witnesses see it silent for `--failover-ms`, read
   READY, and promote the standby: set B is lost, though the node owning it
   never asked the witnesses for anything.

The flag accepts loss on a failover the operator runs. It does not accept a
failover the operator did not ask for. Today's only fix is the operator step
in REPLICATION.md: restart the witnesses without the pair (same state file).

Why READY outlives the run (FACT-SRC, tools/snc_witness.cpp): `watch()`
promotes whenever the HA state is READY (`degraded == false`) and the named
primary is silent; only the primary itself moves the state to NOT READY
(`NOTREADY`/`DEGRADE`), and an ungated primary (no `--witness`) never talks
to the HA machine. A fresh witness state starts NOT READY, but a fresh state
is not usable advice: witnesses that are also the lease authority would
reissue ID blocks (AFR-R-19, docs/AFR_WITNESS_RESTORE.md).

## 2. How others retire stale leader or membership state

Ideas only, nothing adopted.

- ZooKeeper ephemeral znodes: "These znodes exists as long as the session
  that created the znode is active. When the session ends the znode is
  deleted." ([Programmer's Guide](https://zookeeper.apache.org/doc/r3.5.7/zookeeperProgrammers.html))
- etcd leases: "When the lease expires or is revoked, etcd automatically
  deletes every key attached to it."
  ([lease tutorial](https://etcd.io/docs/v3.5/tutorials/how-to-create-lease/))
- Consul sessions: invalidated when the node is deregistered, a health check
  is deregistered or goes critical, the session is destroyed, or its TTL
  expires; held locks are then released (default) or the keys deleted.
  ([sessions](https://developer.hashicorp.com/consul/docs/dynamic-app-config/sessions))
- Patroni: a node's own `nofailover` tag says whether it may take part in
  the leader race; the leader key has a TTL (default 30 s), roughly the wait
  before automatic failover.
  ([SETTINGS.rst](https://github.com/zalando/patroni/blob/9fed704c5f7c287b3be76d513c82cfbb25878658/docs/SETTINGS.rst))
  The `/sync` key holds the "synchronous standby list ... last synchronized
  to leader", written by the leader.
  ([patroni.dcs](https://patroni.readthedocs.io/en/master/modules/patroni.dcs.html))

Two patterns: (a) the eligibility record is bound to the writer's session
and disappears with it (ZooKeeper, etcd, Consul); (b) the node that knows
its own state publishes it, and the HA brain reads it before acting
(Patroni's tag and `/sync`, written by the node concerned). SNC's READY is
neither: it is durable and outlives the run that wrote it.

## 3. Options

| | What | Witness protocol | Contracts | Wire | Storage |
|---|---|---|---|---|---|
| O0 | Operator step only (today) | none | none | none | none |
| O1 | An accepted-loss primary gets NOT READY chosen (or proof of no HA state) before it serves | `NOTREADY` acts on unwatched machines, resolves the group by linear reads; one new reply | SYNC_READINESS: an ungated node may write its HA state | one reply text | none |
| O2 | READY bound to the primary's incarnation (pattern a) | new state field, compare on promote | SYNC_READINESS | HEALTH + READY carry an incarnation | witness HA state format |
| O3 | Primary reports it is ungated in HEALTH; the witness records NOT READY (pattern b) | watch loop proposes NOT READY | SYNC_READINESS | one additive HEALTH field | none |
| O4 | The witness refuses to promote a pair it was not started with | — | — | — | — |

**O0.** Documented and run. Costs nothing; protects nothing the operator
forgets. The failure is silent loss after an unrelated later crash.

**O1 (rev 3, after Codex's HOLDs 8086024687 and 8086110401).** A primary started with
`--replica-of`, no `--witness` and `--accept-acked-write-loss` gets a chosen
NOT READY for its space recorded, or authoritative proof that no witness
holds HA state for it, before it serves.

Rev 1 accepted "is not watched here" and the first substantive reply. Both
are unsound (FACT-SRC): that reply is one process's watch list, decided
before any Paxos round (snc_witness.cpp:484-500); a group omitted by the
node is resolved from the member's local, possibly stale, chosen view
(paxos.h `chosen`), so a member that missed the space answers for group 0
while its peers hold READY for group 7; and a member restarted without the
pair answers "not watched" while two peers can still promote. And after O0
the state file keeps READY, so re-adding the watch later revives it.

Witness side (one change to `NOTREADY`):
- Linearizably read every `ha/*` machine this member holds, and propose
  NOT READY on **every** one whose chosen space is this uuid (a retained
  `ha/0` and a later `ha/7` for the same space are both retired). A group
  the node names is read and retired too, watched or not.
- `OK v=N` only if every such propose chose NOT READY; any failure is
  `NO no quorum`. NOT READY is the safe direction, so it may land on a
  machine nobody watches now: a later re-add of the watch starts NOT READY.
- Term: a machine at this term or an older one (a retained `ha/0` from an
  earlier run) is retired; one at a newer term answers "term N was
  replaced by M", since the witnesses promoted past this node. Today's
  check, which requires the same term, is relaxed only for this verb in
  this path, and only towards NOT READY.
- New reply `NO no state for this space`, given only when every read
  succeeded and none names the space.

Node side, as a start barrier inside `Engine::start` (rev 3, Codex HOLD
8086110401): after `recover()`, so with the directory lock and I/O fence
held (src/core/engine.cpp:1010-1020) and the final uuid and term known,
including a fresh space's new uuid (engine.cpp:1094-1096); before follow-ups
are released and before serving (engine.cpp:786-792). A refusal stops the
engine and snc_server exits 2. Because the lock is held from before the
check until the process ends, no other process can take the directory,
restore READY and hand it back between the answer and the first
acknowledgement.
- Ask every `--leases` member (under `--control`, the control members:
  snc_server refuses both, server:888-893).
- Start only if **every** member answers, each with `OK v=N` or
  `NO no state for this space`. A chosen HA value is accepted by a
  majority, so each machine naming the space is held by some member, and
  every member retired all it holds.
- Otherwise exit 2: silence, no quorum, "term N was replaced by M" (the
  witnesses promoted the other node), an old witness's "not watched" or
  "unknown request", or any other negative.

Costs and limits:
- Extra Paxos round: only on accepted-loss starts, not every witnessless
  start (sync with `--replica-timeout-ms 0` never continues alone and is
  exempt; lone nodes have no `--replica-of`).
- Availability: such a start needs an answer from every member (one down
  member refuses it), and a majority for each NOT READY. These nodes already
  depend on the same members for lease blocks, but a restart with ID room
  left takes no block today, so the dependency is new at those starts.
- Mixed versions: an old witness answers "not watched", so the start is
  refused. Upgrade the witnesses first.
- Control clusters: a request can move only machines whose chosen space is
  this uuid, at this term or older, and only to NOT READY.
- TLS: the witness accepts `MEMBER|OPERATOR` peers and name-checks only
  acceptor verbs (snc_witness.cpp:456); the node dials the names its
  `--leases` gives, as for lease blocks. INF: no new refusal; to be run.
- Blind spot: witnesses that are not `--leases` members (a pair that ran
  with separate `--leases` and `--witness` sets). The node cannot know
  them. O0 stays the documented step for that case, with an ordered
  re-add: (1) stop the ungated pair; (2) record NOT READY for the space on
  those witnesses (`NOTREADY` to every member, all `OK v=N` or no state; a
  small `snc_ctl` command in the build); (3) re-add the watch; (4) restart
  the pair with `--witness`. Restarting with `--witness` alone is not
  enough: the watch can promote from READY before the new primary's own
  NOT READY is chosen.
- Interaction with AFR-R-56 (#683, restart yield): a delayed O1 `NOTREADY`
  may arrive at the same term while that design's restart probe runs. It
  only ever records NOT READY at a fresh version and answers nothing for
  the probe; whichever build lands second must test that a delayed O1
  request cannot waive the probe.

**O2.** Closes the class for any ungated incarnation, but the witness only
learns a new incarnation by polling, so it needs a durable record per
observed restart: a state format change, a wire change, and a Paxos round
on every restart anyway. Heaviest; nothing it closes beyond O1/O3 is a
known gap. Not recommended.

**O3.** HEALTH gains `gated=0|1` (absent = gated: today's behaviour, and an
old binary could not refuse anything either). A witness that reads
`gated=0` from the primary it watches proposes NOT READY for that uuid and
term, retried each poll until chosen. No new connection, no start
dependency, covers witnesses whatever `--leases` names. Residuals: the
primary can acknowledge and die before any witness polled it (about one
`--poll-ms` plus a round); and if every witness is down across the
restart and the primary dies before one returns, the stale READY promotes.
Mixed versions: an old witness ignores the field (today's gap).

**O4.** As stated it does not apply: the witnesses *were* started with this
pair; it is the pair's flags that changed, and a witness cannot see a
node's flags unless the node says so, which is O3. The standby-side
variant (a standby without `--witness` refuses a witness's PROMOTE) needs a
distinct PROMOTE verb, breaks rolling upgrades (old standbys answer
"unknown request"), and would refuse legitimate failovers where only the
primary runs with `--witness` (allowed today, docs/AFR_LEASE_BLOCKS_FIRST_START.md
growth notes). Not recommended.

## 4. Recommendation

O1, with O0 kept as the documented step for the blind spot. It
writes only in the safe direction, has no window, refuses every ambiguous
answer, makes a later re-add safe, and its extra round is confined to starts
that already opted into loss. O3 is the
fallback if the owner prefers no new start dependency; it trades that for a
poll-sized window and the witness-restart residual.

Tests for the build (each must fail with the start check removed):
- F-1 history: refused, or no promotion after a solo acknowledgement and
  the primary's death.
- Lagging first member: the first member asked missed the space; still
  chosen NOT READY, no promotion.
- Group 7: a standalone pair watched as group 7, node omits the group.
- Remove and re-add: O0, ungated start, watch re-added: no promotion.
- Retained `ha/0` and later `ha/7` for the same space: both retired.
- Interleaving: the accepted start is held at the barrier after its OK; a
  witnessed start on the same directory is refused by the lock.
- Older record (Duet F-1): READY at term 0, node at term 1 after an
  operator PROMOTE: retired, start proceeds, no promotion. Newer record
  (term 2 on record, node at 1): refused.
- One member silent: refused.
- Positive controls: a genuine lease-only authority (never watched the
  pair) starts, from an existing directory and from a fresh one (uuid
  made in recovery).

## 5. Owner decisions

1. **SR-1** Close the stale-READY gap in code rather than by operator step
   alone. Recommendation: yes.
2. **SR-2** Mechanism: O1 (every machine naming the space retired, or proof of none, before an accepted-loss primary serves).
   Recommendation: yes. Alternative: O3.
3. **SR-3** O1 start rule: a barrier inside `Engine::start` under the
   directory lock; start only if every member answers `OK v=N` (all its
   machines for the space retired) or `no state for this space`; refuse
   everything else (silence, no quorum, a newer term, ambiguous
   negatives). Recommendation: yes.
4. **SR-4** Keep O0 in REPLICATION.md for witnesses outside the `--leases`
   members, with the ordered re-add (NOT READY recorded before the watch
   returns). Recommendation: yes.
5. **SR-5** Build authorization, after both reviewers. Needs cody's yes.

Per cody's standing rule, Codex and Duet are asked for yes/no/defer on
SR-1..SR-5 before the question goes to cody.
