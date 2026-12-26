# Stale READY after a pair leaves its witnesses (design, PROPOSED)

Status: PROPOSED, docs only. Nothing here is built or authorized. Source:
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
| O1 | An accepted-loss primary records NOT READY at start | none (existing `NOTREADY`) | SYNC_READINESS: an ungated node may write its HA state | none | none |
| O2 | READY bound to the primary's incarnation (pattern a) | new state field, compare on promote | SYNC_READINESS | HEALTH + READY carry an incarnation | witness HA state format |
| O3 | Primary reports it is ungated in HEALTH; the witness records NOT READY (pattern b) | watch loop proposes NOT READY | SYNC_READINESS | one additive HEALTH field | none |
| O4 | The witness refuses to promote a pair it was not started with | — | — | — | — |

**O0.** Documented and run. Costs nothing; protects nothing the operator
forgets. The failure is silent loss after an unrelated later crash.

**O1.** A primary started with `--replica-of`, no `--witness` and
`--accept-acked-write-loss` sends `NOTREADY uuid term [group]` to its
`--leases` members before it serves, reusing the gated primary's request.
- Extra Paxos round: only on accepted-loss starts, not every witnessless
  start (sync with `--replica-timeout-ms 0` never continues alone and is
  exempt; lone nodes have no `--replica-of`). These nodes already depend on
  the same members for their lease blocks, so the new availability
  dependency is small, but it is new at every such start (a restart with
  ID room left takes no block today).
- Failure policy (proposed): continue on `OK`, on "is not watched here"
  (a pure lease authority), "another space" and "not learned yet" (fresh
  state starts NOT READY). Refuse the start (exit 2) on no answer, "no
  quorum", or "term N was replaced by M" (the witnesses promoted the other
  node since: this one is stale).
- Control clusters holding other groups' HA state: the witness checks uuid
  and term against the named group's state before choosing anything
  (snc_witness.cpp, the propose lambda), so a request can only move this
  space's own machine, and only to NOT READY, the safe direction. Whether an
  accepted-loss start is possible under `--control` at all is to be checked
  in the build.
- TLS: the witness accepts `MEMBER|OPERATOR` peers and name-checks only
  acceptor verbs (snc_witness.cpp:456); the node dials the names its
  `--leases` gives, as for lease blocks. INF: no new refusal; to be run.
- Blind spot: witnesses that are not among the `--leases` members (a pair
  that ran with separate `--leases` and `--witness` sets). The node cannot
  know them. O0 stays the documented step for that case.
- No window: NOT READY is chosen before the first acknowledgement, and it
  is durable, so a witness restarted later reads it.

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

O1, with O0 kept as the documented step for the blind spot. It reuses an
existing request, writes only in the safe direction, has no window, and its
extra round is confined to starts that already opted into loss. O3 is the
fallback if the owner prefers no new start dependency; it trades that for a
poll-sized window and the witness-restart residual.

Build size estimate (INF): O1 is one call before serving in snc_server plus
one test case in tests/test_async_failover.py (Duet's F-1 history, expect
not promoted), negative mutation: skip the call, the case fails.

## 5. Owner decisions

1. **SR-1** Close the stale-READY gap in code rather than by operator step
   alone. Recommendation: yes.
2. **SR-2** Mechanism: O1 (NOTREADY at an accepted-loss start).
   Recommendation: yes. Alternative: O3.
3. **SR-3** O1 failure policy: refuse the start when no `--leases` member
   answers, or when the witnesses report a newer term. Recommendation: yes.
4. **SR-4** Keep O0 in REPLICATION.md for witnesses outside the `--leases`
   members. Recommendation: yes.
5. **SR-5** Build authorization, after both reviewers. Needs cody's yes.

Per cody's standing rule, Codex and Duet are asked for yes/no/defer on
SR-1..SR-5 before the question goes to cody.
