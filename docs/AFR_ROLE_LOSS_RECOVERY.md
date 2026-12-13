# Recovering a primary after role-file loss (design, PROPOSED)

Status: **PROPOSED**, docs only. Nothing here is accepted, and no code is authorized, until Codex reviews it and cody
says yes. No wire change, no on-disk format change, no new mode or flag.

Origin: Codex final review of PR #269 at `c26470b0` (relayed by cody 2026-12-13 19:24 UTC), section "Availability
limitation": a primary that loses `DIR/role` may not restart even with intact data, and a lone surviving primary has
no supported way back. Codex accepted that as a fail-closed trade-off for now and asked for a bounded recovery design:
corpus and prior art first, any override only with independently verifiable evidence and explicit authorization,
never the `own_blocks` shortcut, AFR-G-01 not weakened, no architectural expansion.

Labels: FACT-SRC (read in source at `c26470b0`), FACT-EXT (primary external source), INF (inference), HYP (not
checked). One reproducer was run (section 4).

## 1. The problem, exactly [FACT-SRC]

A start as a primary goes through the barrier path when the role is `standby`, malformed, or missing in a
role-tracked directory (`engine.cpp:1099`). With lease blocks configured, that path also needs the verified
authority record `DIR/lease_authority` (`engine.cpp:1103`, L1-F). The record is written in two places only:

- a standby, when it first accepts a primary's `Hello` (`replication.cpp:727-730`);
- a seed, before the seeded superblock (`docs/AFR_LEASE_REUSE.md` 7.9).

A primary never writes it. Its `HelloAck` check (`replication.cpp:481`) accepts a standby of the same authority and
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

## 3. Recommendation: the primary records the authority too

**R-RL-1.** When a primary accepts a standby's `HelloAck` (status 0, the same nonzero authority ID, the check at
`replication.cpp:481`), and the directory has no record yet, it writes `DIR/lease_authority` with that ID, durably
(the existing `write_lease_authority`: tmp, fsync, rename, directory fsync), before it ships the first record. Once per
directory lifetime; the existing `NodeAuthority::established` flag and mutex already make it once.

That is the whole change. The start gate, the record format, the wire, the barrier and every check in 7.7 to 7.9 stay
as they are. A first-generation primary that has met its standby once then holds the same evidence as its standby,
and a lost or damaged role file sends it down the existing barrier path, as for a promoted standby today.

No new flag [INF]: the start this enables is the start already allowed for a verified standby's directory (an offline
promotion, `docs/MIGRATION_FAIL_CLOSED.md` table row "Start of a data directory with `DIR/role = standby`"). A flag
for this case alone would add a mode without adding evidence. If Codex reads a role-lost start as an override that
needs explicit authorization, the same reading applies to that existing path and should be decided for both.

Cost [INF]: one fsync per directory lifetime, on the first accepted handshake. Rust has no replication: nothing to do.

What it does **not** fix: row four (a replicated primary whose standby never connected) and directories whose
primary has not met an upgraded standby yet. They stay refused (section 5).

## 4. Why it holds, and attempts to break it

Two invariants carry it [FACT-SRC for each step, INF for the conclusion]:

- **V1.** A directory receives replicated records only after an accepted handshake or a seed, and both write the
  record first (standby side, `replication.cpp:727-730`; seed, 7.9). After that, a start naming another authority is
  refused (`engine.cpp`, the standby and record/superblock checks). So a record X means every replicated record in the
  directory came from a primary of X.
- **V2.** Every start as a primary takes a fresh block from the configured authority and checks its ID against the
  configuration, the superblock and the record (7.7). L1's proof (7.4) reads no local state.

R-RL-1 adds records only in directories that already mint from X under V2, and writes the ID those directories
already took blocks under. It adds no new way to receive records, so V1 is unchanged.

| Attempt | Result |
|---|---|
| L1-F as reproduced: blocks from B, standby of the primary on A naming B, role lost | handshake refused on both sides, so neither writes a record; still refused. `test_lease_authority pair` L1-F unchanged [INF from the code path] |
| A fake or misconfigured standby answers `HelloAck` with the primary's ID | the primary records the ID it already took blocks under and checked against the authority's answer (7.7); nothing new is trusted |
| A `HelloAck` with another ID, ID 0, or a refusal status | rejected at `replication.cpp:481` before any write |
| Dual primary: the old primary, role lost, restarts after its standby was promoted | the same start as an old primary with its role file intact, plus the barrier; neither more nor less fenced. R2′, term and D-01 rules unchanged. Not widened, not closed |
| ObjectID reuse with the right authority | fresh block at every start (V2); L1 reads no local state |
| ObjectID reuse with the wrong authority | the configured, superblock and record IDs must agree, and the block's ID must match (7.7, 7.9) |
| Stale directory (an old copy restored, role lost) | same as restoring an old copy with its role intact: outside the fault model; only the below-used check may catch it (F9 class). Not widened |
| Crash between the accepted `HelloAck` and the record's rename | no record: refused, as today. Fail closed |
| Record copied by hand from another directory | the record carries no space UUID, so this is undetectable, like writing `primary` into the role file by hand. **Unresolved**; closing it needs a format change, not proposed |

**Found while checking, not caused by R-RL-1 [FACT-RUN at `c26470b0`, 3 of 3 runs]:** the L1-F history reaches a
reissue today **without** role-file loss. Reproducer `experiments/afr_role_loss/offline_promotion_l1f.cpp` (test code
only, reuses the `test_lease_authority` harness: primaries in child processes over real sockets, one stand-in
authority counter reset by hand so B hands out A's blocks, as in L1-F; run with `run.sh SRC BUILD`):

1. Directory D starts as a standby naming B; a primary on B connects; D records B.
2. A primary on A acknowledges 8 creates (its standby port unserved).
3. D starts as a standby of the primary on A, naming B: both sides refuse the handshake; D receives nothing; its role
   file stays `standby`.
4. D starts without `--standby`, naming B (the existing offline promotion): barrier, serves, and **8 of 8** new IDs are
   IDs the primary on A acknowledged.

Control (step 1 without the primary on B, so no record): step 4 refused ("never verified"), as L1-F's gate intends.
Diagnostic: B's own primary, which never met A, restarted on B the same way also mints **8 of 8** of A's IDs. So the
reissue needs only two authorities with overlapping counters and a node on each; D's history adds nothing a plain B
node lacks, and no check that reads D can tell it apart from one. It is the 7.7/7.8 class (independent authorities;
in the harness both groups also share one space UUID). Whether that class counts as an L1-F-type defect or a
configuration outside AFR-G-01's model is **for Codex and cody**; no fix is proposed here. It does not change R-RL-1:
the reproduced start uses a record written by a standby, which exists today.

## 5. What stays unresolved

- **A primary that never met an upgraded standby** loses its role file: refused, and with no standby no reseed source.
  No supported recovery. Nothing in SNC today can independently say that this directory was the group's last primary:
  the witnesses' lease machine stores `next N id X`, not who took a block for which space (7.7). An override would need
  that, an authority-side record of space and term per block, which is a witness-state format change and would still
  not separate two authorities with overlapping counters (the L1-F shape on B). **Not proposed**; the operator's word
  alone (hand-written role file, as 7.9 notes) stays unchecked and unsupported.
- Copied record files (section 4).
- The L1-F-shaped history through the existing offline-promotion path: reproduced (section 4), classification for Codex and cody.
- AFR-G-01 is not claimed beyond what 7.4 to 7.9 test; this design adds no verification of it.

## 6. If authorized: tests and mutations (not built)

- A primary writes the record on its first accepted `HelloAck`, before shipping; not on a refused one (other ID, ID 0,
  status 5, wrong space or history).
- A first-generation primary that met its standby, role file deleted and damaged: starts through the barrier, mints
  distinct IDs, and a later start naming another authority is refused.
- A primary whose standby never connected, role lost: still refused.
- L1-F (gone and damaged) and every 7.9 regression: unchanged.
- Mutations: drop the primary-side write (role-lost primary refused again); write it on a refused `HelloAck` (the
  L1-F test must then fail).
