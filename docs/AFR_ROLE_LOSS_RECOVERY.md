# Recovering a primary after role-file loss (design; R-RL-2 IMPLEMENTED in #279)

Update 2026-12-14: R-RL-2 (section 3) was authorized by cody (2026-12-13 23:10 UTC) and merged in PR #279 as
`04a8a2be`; see `docs/AFR_ROLE_LOSS_R_RL2_IMPL.md`. RL-B stays UNRESOLVED and AFR-G-01 PARTIAL. The text below is the
design as approved.

Status: **PROPOSED, revision 3**, docs and test code only. Nothing here is accepted, and no engine code is
authorized, until Codex reviews it and cody says yes. No wire change, no on-disk format change, no new mode or flag.

Revision 2 answers Codex's review of revision 1 (`3e0262d`, relayed by cody 2026-12-13 20:49 UTC): **HOLD**. RL-A:
the record R-RL-1 wrote survived a later standby period, which reopens L1-F (confirmed below, 8 of 8). RL-B: classify
the two-authority reissue. The reproducer now asserts every expected outcome. Revision 1's R-RL-1 is **withdrawn**
in favour of R-RL-2 (section 3).

Revision 3 answers Codex's re-review of `b5a0d8a` (relayed by cody 2026-12-13 22:06 UTC, CONDITIONAL APPROVE for
documentation merge): RL-C, the crash points of the invalidation rule, are stated case by case (section 3), with
fail-closed unlink/fsync handling and crash tests added to the obligations (section 7); RL-B stays UNRESOLVED and its
premise is a separate owner contract decision (section 5). Documentation approval is not approval to implement R-RL-2.

Origin: Codex final review of PR #269 at `c26470b0` (relayed by cody 2026-12-13 19:24 UTC), section "Availability
limitation": a primary that loses `DIR/role` may not restart even with intact data, and a lone surviving primary has
no supported way back. Codex accepted that as a fail-closed trade-off for now and asked for a bounded recovery design:
corpus and prior art first, any override only with independently verifiable evidence and explicit authorization,
never the `own_blocks` shortcut, AFR-G-01 not weakened, no architectural expansion.

Labels: FACT-SRC (read in source on main `003d1457`, which includes #269 as `f7a8d4c`), FACT-RUN (run on that
tree), FACT-EXT (primary external source), INF (inference), HYP (not checked). **EMULATED** marks a rule the test
writes or removes files to model; the engine is unchanged.

## 1. The problem, exactly [FACT-SRC]

A start as a primary goes through the barrier path when the role is `standby`, malformed, or missing in a
role-tracked directory (`engine.cpp:1099`). With lease blocks configured, that path also needs the verified
authority record `DIR/lease_authority` (`engine.cpp:1103`, L1-F); since N3 (`docs/AFR_SPACE_LINEAGE.md` 4, cluster
admission slice 5) it needs it without lease blocks too. The record is written in two places only:

- a standby, when it first accepts a primary's `Hello` (`replication.cpp:729`);
- a seed, before the seeded superblock (`docs/AFR_LEASE_REUSE.md` 7.9).

A primary never writes it. Its `HelloAck` check (`replication.cpp:482`) accepts a standby of the same authority and
records nothing. So:

| Directory, role file lost or damaged | Record | Start as primary today |
|---|---|---|
| former standby, verified (handshake or seed) | yes | starts, through the barrier |
| promoted standby, now the primary | yes (kept) | starts, through the barrier |
| first-generation primary that has met its standby many times | **no** | **refused: reseed** |
| primary whose standby never connected | no | refused, no source to reseed from |
| never-verified standby (the L1-F shape) | no | refused (must stay refused) |

The third row is the common case and the one Codex named. Its directory is in fact the best-evidenced copy in the
pair, and it is refused only because the evidence was collected on one side of the handshake.

## 2. Prior art

| System | What it does with lost role or identity metadata | Source |
|---|---|---|
| Kafka KRaft | each metadata directory gets a `directory.id` in `meta.properties`, generated once; the quorum "shouldn't automatically update the directory id, since different values means that the disk was replaced". A replaced disk starts with a new ID as an observer and must be added back as a voter by the operator | FACT-EXT, [KIP-853](https://cwiki.apache.org/confluence/display/KAFKA/KIP-853:+KRaft+Controller+Membership+Changes) |
| ZooKeeper | identity from `myid` in `dataDir`; without the `initialize` marker "an empty data directory will mean this peer will not have voting rights"; joining with no data tree "can be dangerous if ... a rogue 'rm -rf' has removed the data directory" | FACT-EXT, [Administrator's Guide](https://zookeeper.apache.org/doc/current/zookeeperAdmin) |
| etcd | restoring a snapshot overwrites member and cluster ID; this "prevents the new member from inadvertently joining an existing cluster". `--force-new-cluster` keeps data but is "strongly discouraged because it will panic if other members from previous cluster are still alive" | FACT-EXT, [etcd disaster recovery](https://etcd.io/docs/v3.5/op-guide/recovery/) |
| TiKV | Online Unsafe Recovery: the operator names **all** unrecoverable stores; PD rejects a store that is "up and connected"; named stores become Tombstone and "you cannot restart these stores"; documented as lossy | FACT-EXT, [Online Unsafe Recovery](https://docs.pingcap.com/tidb/dev/online-unsafe-recovery/) |
| CockroachDB | a dead node is decommissioned, its store path wiped, and it rejoins as new; a node whose stored cluster ID differs is refused | FACT-EXT, [disaster recovery planning](https://docs.cockroachlabs.com/docs/stable/disaster-recovery-planning), 7.7 of AFR_LEASE_REUSE |
| PostgreSQL | a server is a standby only if `standby.signal` exists at start; without it, it starts as a primary | FACT-EXT, [warm standby](https://www.postgresql.org/docs/current/warm-standby.html) |
| Patroni | the member holding the DCS `leader` lock becomes read/write; a cluster with "an incompatible Postgres system identifier" is not managed; a former primary rejoins as a replica | FACT-EXT, [Patroni FAQ](https://patroni.readthedocs.io/en/latest/faq.html) |

What SNC takes [INF]:

1. **Lost identity metadata makes a node less privileged, never more** (KRaft, ZooKeeper, etcd). PostgreSQL's
   `standby.signal` is the counterexample: its absence means "primary", the fail-open default SNC already rejected in
   `docs/LEGACY_ROLE.md` and L1-F. Keep the current refusal as the default.
2. **Collect the evidence during normal operation, so recovery needs no judgment** (KRaft's persisted `directory.id`,
   ZooKeeper's `initialize` marker). This is the recommendation below.
3. **A forced recovery is explicit, names the dead members, and is checked by something other than the operator**
   (TiKV refuses a store that is up; etcd panics if old members are alive). SNC has no such independent checker for a
   lone node today (section 5), so no override is proposed.

## 3. Recommendation: R-RL-2, primary evidence that dies at the transition into standby

A durable authority ID names the allocator; it does not say which role the directory last had (Codex). Revision 1's
R-RL-1 used it as if it did: the record a primary wrote outlived a later standby period (RL-A, section 4). Two ways to
stop that were weighed:

| | Mechanism | Verdict |
|---|---|---|
| Separate role-provenance evidence | a primary-only marker (new file, or a superblock flag bit) beside the role file | it must still be removed when the directory becomes a standby, or it says nothing about the latest role; so it is the invalidation rule plus an on-disk addition. Rejected (KISS) |
| **Durable role-transition invalidation** | the existing record is removed whenever a directory enters the standby role from any other role | **Chosen**: same file, same format, one rule |

**R-RL-2** (both parts; neither alone):

1. **Write** (unchanged from R-RL-1): when a primary accepts a standby's `HelloAck` (status 0, same nonzero authority ID,
   `replication.cpp:482`) and holds no record, it writes `DIR/lease_authority` with that ID, durably, before it ships
   the first record.
2. **Invalidate**: a start with `--standby` whose role file does not read exactly `standby` (it reads `primary`, is
   missing or is malformed) removes `DIR/lease_authority` and fsyncs the directory **before** it writes role `standby`
   (`engine.cpp:1005`). A standby restarting as a standby keeps its record. An unlink error other than "no such file",
   or a failed directory fsync, stops the start before the role write (`storage_fatal`, as `write_role` does): fail
   closed, nothing else written.

The start gate is not changed: a missing or malformed role, or role `standby`, still needs the record (L1-F). The
record is still not read as a role. What R-RL-2 makes true [INF, from the two rules and 7.9: a standby receives records only after an accepted handshake, which writes the record first]: **a record present
was written after the directory's last entry into the standby role**, either by a primary that has been a primary ever
since, or by a standby during its current standby period, verified with a primary of the same authority. So a
directory that went primary on B, then standby toward A, has no record and stays refused (section 4).

Costs [INF]: a former primary that rejoins as a standby (role `primary` to `standby`), and a standby that lost its role
file and restarts as one, cannot be promoted or started as a primary until they handshake with a primary again (which
rewrites the record). A rejoining old primary does that at once; if its new primary dies first, the rejoiner is stale
anyway. One fsync per directory lifetime for the write; one unlink and fsync per transition. No new flag.

Crash points of rule 2 (Codex RL-C). Revision 2 wrongly said a crash between the two steps is always refused as a
primary; with an old role `primary` it is not, and it need not be:

1. **After the invalidation, before role `standby` is durable.** The old role stays authoritative. If it is `primary`,
   the next start without `--standby` is an ordinary primary restart (the ambiguous-role gate is not entered; it needs
   no record) with one cost: the record is gone until the next accepted `HelloAck`. No standby records can have been
   accepted in this run before that point [FACT-SRC, main `003d1457`]: `write_role(dir, STANDBY)` (`engine.cpp:1005`)
   writes, fsyncs, renames and fsyncs the directory, and runs before the seed fetch (`:1016`), the shards
   (`rt_->start`, `:1208`) and the receivers (`set_replication`, `:1386`), the only paths that take a seed or
   replication records. A directory whose role reads `primary` last completed a transition into the primary role (a
   standby's role is `standby` until its promotion writes `primary`) [FACT-SRC], so no earlier run left a standby's
   records under that role.
2. **After role `standby` is durable.** The record was removed, and the removal made durable, before the role write, so
   the directory reads `standby` with no record: the offline primary start is refused ("never verified") until a
   handshake or a seed writes new evidence.
3. **Previous role missing or malformed.** Before the role write the role is still missing or malformed, so a start as
   a primary meets the ambiguous-role gate with no record: refused. After it, case 2. The transition grants no primary
   authority at any crash point [INF from the three cases].

**The emulation does not prove filesystem crash ordering**: the reproducer removes and writes files from the test
process, with no crash injected between them. The crash points above are implementation-test obligations (section 7).

Still fail-closed [FACT-RUN, section 4]: a directory without a record never starts as a primary from an ambiguous or
standby role. Where primary status cannot be shown this way (a primary that never met a standby) nothing changes
(section 5).

## 4. Evidence and attempts to break it

Reproducer `experiments/afr_role_loss/offline_promotion_l1f.cpp` [FACT-RUN, main `003d1457`, 3 of 3 runs, every
outcome asserted, exit 1 on a miss; output in `experiments/afr_role_loss/output.txt`; `run.sh SRC BUILD`]. Test code
only; it reuses the `test_lease_authority` harness (primaries in child processes over real sockets; one stand-in
authority counter, reset by hand so B hands out the blocks A gave, as in L1-F). R-RL-1 and the invalidation rule are
**EMULATED** by the test writing or removing `DIR/lease_authority` where the proposal would.

**RL-A** (Codex's counterexample): P is a legitimate primary on B whose standby connects; P then starts as a standby of
the primary on A naming B (handshake refused, nothing received, role file `standby`); its role file is then lost,
damaged or left; P starts as a primary on B, B handing out A's blocks. The primary on A acknowledged 8 creates.

| Model | role left `standby` | role lost | role damaged |
|---|---|---|---|
| current code (main) | refused | refused | refused |
| R-RL-1 (revision 1, emulated) | **8 of 8 reissued** | **8 of 8** | **8 of 8** |
| R-RL-2 (emulated) | refused | refused | refused |

R-RL-1 reopened L1-F, as Codex found, and not only after role loss: with the role left at `standby` the offline
promotion took the primary-written record too. **R-RL-1 is withdrawn.** R-RL-2 keeps the current gate's outcome in all
three.

**Recovery** (what the proposal is for): P met its standby on B, no standby period, role file lost or damaged, restarted
on B. Current code: refused. R-RL-1 and R-RL-2 (emulated): started.

**Negative mutations** (each makes the reproducer exit 1): the invalidation removed (R-RL-2 rows reissue); the R-RL-1
write removed (its rows refuse); the RL-B control expected to start.

Other attempts [INF]:

| Attempt | Result under R-RL-2 |
|---|---|
| Primary-written record, role file lost, then started with `--standby` | role reads missing, not `standby`: record removed first |
| Promoted standby (record kept), later rejoins as a standby of another primary | role `primary` to `standby`: removed; rewritten only by an accepted handshake |
| A fake standby answers `HelloAck` with the primary's ID | the primary records the ID it already took blocks under (7.7); nothing new is trusted |
| Dual primary, ObjectID reuse with the right authority, wrong authority, stale directory, crash orders | as revision 1: no path is widened; fresh block at every start; ID agreement checks unchanged; crash leaves no record |
| A record copied by hand into another directory | undetectable (the record carries no space UUID), like a hand-written role file. **Unresolved** |

## 5. RL-B: two independent authorities [classification for Codex and cody]

Update 2026-12-14: cody accepted the premise "one space UUID belongs to exactly one authoritative lease-allocation
lineage" as a premise of AFR-G-01 (`docs/handoff/SPACE_LINEAGE_Owner_Decision.md`). The detection and refusal design
is `docs/AFR_SPACE_LINEAGE.md` (PROPOSED). RL-B stays UNRESOLVED until that design is reviewed. The text below is
unchanged.

FACT-RUN (same reproducer, asserted): a directory verified on B as a standby, refused as a standby of the primary on
A, started as a primary on B with its role file **intact** (today's offline promotion) issues **8 of 8** IDs A
acknowledged; without the record (control) it is refused. With A's group in a **different** space UUID the same 8 IDs
are issued (bitwise), in B's space. The #275 revision 1 diagnostic: B's own primary, which never met A, does the same.
So the collision needs only two authorities whose blocks overlap and a node minting on each; it is not a successful
mismatched handshake, and every handshake between A and B was refused.

FACT-SRC / FACT-EXT inputs:
- AFR-G-01: an ObjectID "is never reused **within a space**" (`docs/SNC_GUARANTEES.md`).
- A replication group is one space (`docs/CONTROL_PLANE.md`); slots move only under `--control`, where every group
  takes blocks from the one control quorum (7.7). Seeds and handshakes refuse another space or authority (7.9).
- A space binds to an authority only locally: the superblock records the authority at the first block (7.7). Nothing
  registers a space with an authority: the `leases` machine stores `next N id X` only.
- `snc_server --space-uuid` (`tools/snc_server.cpp:664`) lets an operator initialize any group with a chosen space
  UUID, and `--control` maps name it too.

Classification [INF], one recommendation, **UNRESOLVED** until ruled: **an invalid, unsupported multi-authority
deployment, currently not detected.**
- Different spaces on different authorities are two independent deployments; their IDs may coincide bitwise, and
  AFR-G-01, scoped to a space, is not violated by its words.
- One space served by two authorities needs two independently initialized groups to get the same space UUID (or a
  copied directory). That is reachable: an operator can supply the UUID (`--space-uuid`, a `--control` map), and
  nothing refuses a duplicate, because the space-to-authority binding lives only on each node. It must not be dismissed
  as impossible (Codex). The reproducer's shared UUID is the harness's fixed `kUuid`.
- So it is not "a supported configuration insufficiently fenced", and it is not a hole in the namespace contract as
  written, **provided** "one space UUID belongs to one authoritative lease lineage" is a premise of AFR-G-01. That
  premise is implicit today. Whether to adopt it, and whether to enforce it at initialization, is a **separate owner
  contract decision** (Codex), **not part of this role-loss patch**. Until it is made, AFR-G-01 stays **PARTIAL** and
  the same-space two-authority collision stays **UNRESOLVED**.

What would settle it: (1) an enumeration, with a test each, of every way a directory obtains its space UUID and
authority (init, `--space-uuid`, `--control` map, seed, rejoin, promotion, offline promotion, `--adopt-role` on a
legacy directory whose authority reads 0) showing none gives one space two authorities without a duplicate UUID or a
directory copy; (2) a ruling whether ObjectIDs must also be unique across spaces (nothing found that moves objects
between spaces or authorities, INF); (3) if fencing is wanted, the natural place is the authority recording the spaces
it serves, a witness-state change, not proposed.

## 6. What stays unresolved

- **A primary that never met a standby** (or not since its last entry into the standby role) loses its role file:
  refused, and with no standby no reseed source. No override is proposed: nothing independent can say the directory
  was its group's last primary (the authority records no space or term per block, and that still would not separate
  two overlapping authorities). The operator's word alone stays unsupported.
- RL-B (section 5): UNRESOLVED pending classification.
- Copied record files (section 4).
- AFR-G-01 stays PARTIAL; this design adds no verification of it.

## 7. If authorized: implementation obligations (not built)

- Both R-RL-2 rules in the engine; unlink and directory-fsync failures checked and fail closed (no role write after
  them). The reproducer's RL-A and recovery rows rerun against the real code instead of the emulation.
- Crash-point tests (real crash or kill between the steps, then restart), one per case of section 3: (1) old role
  `primary`, killed after the invalidation and before the role write: restarts as an ordinary primary, no record, and
  no standby record was accepted; (2) killed after role `standby` is durable: record absent, offline primary start
  refused until a handshake or seed; (3) old role missing or malformed, killed at either point: never starts as a
  primary. Also: a failed unlink or fsync (injected) stops the start with the role unchanged.
- Role-transition tests: a promoted standby that rejoins (record gone until the handshake, then rewritten); a standby
  restarting as a standby keeps its record; a refused `HelloAck` writes nothing.
- Mutations: each rule removed alone (RL-A reissues, or recovery refuses).
- `test_lease_authority` and `test_lease_witness` unchanged and green; full suites with sanitizers.
