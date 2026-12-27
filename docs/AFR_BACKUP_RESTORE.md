# Backing up and restoring an SNC node (design)

Status: **DECIDED** 2026-12-26 (cody, `docs/handoff/BR_Owner_Decision.md`): BR-1, BR-2, BR-3 and BR-5 accepted, BR-4
deferred. The operator procedure as adopted is `docs/BACKUP_RESTORE.md`; where it differs from 4.1/4.2 below it wins
(backup step 4 now removes `history` in the stage, Duet's BR-2 suggestion, run S1-S4, section 9). Below is the design
as reviewed at revision 3, unchanged. Labels follow `docs/ENGINEERING_PRINCIPLES.md`: FACT-SRC (read in code here),
FACT-RUN (run here), EXT (outside source, cited), INF (inference), HYP (untested idea).

Question (Duet on PR #638; open owner question in `AFR_001_DURABILITY_CONTRACT.md` 2.7): how does an operator back up
and restore an SNC node safely, and is a plain `cp`/`rsync` copy put back in place in or out of contract?

## 1. Recommendation in one paragraph

**A backup is a copy of a stopped node's whole data directory. A restore is declared, and a declared restore forks.**
Stop the node (in a pair, the standby), copy the whole directory, start it again. To restore, stop every member of the
group, put the copy on one node, **delete its `history` file**, start it as the group's primary, and reseed every
other member. Deleting `history` makes today's engine fork a new history ID at start (FACT-SRC, FACT-RUN), which is
the restore's "new timeline": every standby that followed the old history is refused instead of silently mixing two
histories (section 2, R2b). Every primary start already takes a fresh lease block (FACT-SRC), so a restored node never
mints an ID again **provided the lease authority is current** (not lost or rolled back) or, if it was, refound ran with
evidence covering every grant (section 4.2 step 1); otherwise the RF-2 limit applies and no promise is made. Nothing needs building; the procedure, the contract rows and one acceptance test are the work.
Scope is a standalone node or a static pair. A witness-HA pair restores the same way only if no failover happened
since the copy; after one, the restored node refuses to start and serves nothing (fails closed, section 2,
H2), so witness-HA restore stays out of contract for now. Since AFR-R-56 (#696) the H1 start also needs
`--resume-single-copy <term>`, because its standby is cleared (step 5). Copies of a running directory, restores without the fork,
and restoring one group of a multi-group cluster stay out of contract. Detecting an undeclared put-back stays open
(BR-4).

## 2. What today's code does (verified)

| # | Fact | Label |
|---|---|---|
| T1 | Every start as a primary takes a fresh block from the named lease authority and refuses one below what the directory used (`engine.cpp:1262-1273`, `take_lease_block` `:2343-2360`). A put-back copy therefore mints above every ID issued since the copy. | FACT-SRC, FACT-RUN (R1, R3) |
| T2 | `DIR/history` (AFR-R-33) changes only when recovery drops an incomplete atomic group, or when a **primary** starts with the file missing or damaged: it writes a fresh random ID and logs "new history; its standbys must be reseeded" (`open_history`, `engine.cpp:216-256`). A standby with data and no history file refuses to start (`engine.cpp:1248-1260`). | FACT-SRC, FACT-RUN (R2c, R3) |
| T3 | A standby is admitted only on the same space, term, authority and history (`Receiver::admit`, `replication.cpp:805-823`). Then the primary positions it: a standby ahead of the primary is refused as diverged (`:463`, message `:449`); otherwise only the CRC of its **last** record is compared (`:466-476`). | FACT-SRC |
| T4 | Nothing at start compares the directory with anything outside it (the witness keeps one global `next`, no per-node or per-space record: `snc_witness.cpp:254-283`). A put-back copy starts with no warning. | FACT-SRC, FACT-RUN (R1) |
| T6 | The lease authority's state is not in the data directory. `DIR/lease_authority` is 20 bytes: a magic, the authority's 64-bit **ID** and a CRC (`storage.cpp:395-404`); it names which authority to trust, nothing more. The directory's own lease state is the held block `[lease_lo, lease_hi)` and `next_lease` in the superblock (`wal_format.h` `Superblock`). The authority's allocation state, the next unissued lease, lives in the witnesses' `leases` machine as `next N id X` (`snc_witness.cpp:262-297`). A put-back directory therefore carries an old block but never an old `next`; T1's fresh block comes from the witnesses' current `next`. T1 holds only while the authority itself is not rolled back, which is refound's case (T5). | FACT-SRC (answers Duet N-2) |
| T5 | Witness state has its own rule: never restored in place (`PAXOS_BALLOTS.md` 9.4); a declared restore of the lease authority goes through the built **refound** procedure (`AFR_AUTHORITY_REFOUND.md`, `snc_ctl refound-state`, `--rebind-authority`). | FACT-SRC (docs) |

Runs (`experiments/afr_backup_restore/restore_today.py`, real `snc_server` processes, one shard, one lone witness as
lease authority; 3 runs, identical, `output_ba544a2f.txt`):

- **R1, standalone node, cold copy put back:** starts with no warning; a deposit acknowledged after the copy is gone;
  an object created after the copy is not found; the next create's ID is above it (fresh block). Expected for a
  restore; silent for an accident.
- **R2a, sync pair, the primary's cold copy put back, standby untouched, nothing written before it reconnects:** the
  standby is ahead and refused ("has records this primary does not ... reseed it"); the primary stays degraded. Safe.
- **R2b, the same, but the restored primary first writes as many records as were lost, the last byte-identical to the
  standby's last** (a deposit to another object, then the same deposit to the same object at the same version): the
  standby is admitted **in sync**. Promoted, it serves a balance the primary had lost and never acknowledged in its
  new history: primary `(1000, 1001, 1002)`, promoted standby `(1001, 1001, 1002)`. Silent divergence of an acked
  in-sync standby. Registered as **AFR-R-55** (`SNC_GUARANTEES.md` 13; number provisional if another thread took it).
  Same root as AFR-R-33's Codex note (tail equality does not prove continuity), reached by a restore instead of a torn
  group. INF: the coincidence needs one identical tail record, which is likely only for repeated idempotent-looking
  traffic, but nothing bounds it.
- **R2c, R2b with the copy's `history` deleted before the start:** the primary forks; the standby is refused
  ("another history"); the primary stays degraded until the standby is reseeded. R2b is closed by T2 alone.
- **R3, the standby's cold copy (taken while the primary kept serving), restored on its own node with `history`
  deleted and started without `--standby` (offline promotion):** forks, takes a fresh block, serves the balances
  acknowledged at the copy.

Witness-HA runs (`experiments/afr_backup_restore/ha_restore.py`, the `tests/test_health.py` pair: two nodes, two
shards, three witnesses that are also the lease authority; 3 runs, identical, `output_ha_6e57701a.txt`):

- **H1, no failover since the copy:** both nodes stopped, n0's copy put back with `history` deleted, n1 cleared. n0
  starts with its first-start command as primary at term 0, forks, serves the copy's balance; the witnesses record it
  NOT READY until n1 is reseeded with `--seed-from`, then READY. n0 killed: the witnesses promote n1, which serves
  the deposit made after the restore. The procedure works unchanged.
- **H2, a failover since the copy** (n0 killed, n1 promoted to term 1 and written to, then stopped): n0's copy (term
  0) put back the same way starts, is answered "term 0 was replaced by 1", withdraws (role `f`, clients get
  `E_STANDBY`), and the witnesses' record is unchanged. **Fails closed.** No operator path back was found without
  changing witness state, which the procedure must not do (T5).
- **Since AFR-R-56 (#696, `tests/test_backup_restore.py`):** H1's restart with n1 cleared needs
  `--resume-single-copy <term>` (the record names n0 primary at that term), since a restarted primary does not serve
  while its standby does not answer. H2's copy no longer starts fenced: the linear record read names n1 primary at
  term 1, so n0 refuses with exit 6 before it serves. The witnesses' record is unchanged, as before.

## 3. How others solved it (prior art)

| System | What it does | Label |
|---|---|---|
| PostgreSQL, file-system backup | "The database server *must* be shut down in order to get a usable backup"; partial copies do not work ("file system backups only work for complete backup and restoration of an entire database cluster"); `rsync` while running, then a short shutdown and `rsync --checksum`, gives a consistent copy with little downtime. [1] | EXT |
| PostgreSQL, timelines | "Whenever an archive recovery completes, a new timeline is created to identify the series of WAL records generated after that recovery", so WAL of the restored history never mixes with the original's. [2] | EXT |
| etcd | `snapshot restore` "overwrites some snapshot metadata (specifically, the member ID and cluster ID)", which "prevents the new member from inadvertently joining an existing cluster"; "the restore must start a new logical cluster"; all members restore from the same snapshot. A file copied out of the data directory has no integrity hash. [3] | EXT |
| MongoDB replica set | Restore onto one node, drop its `local` database (replication identity and oplog), start it as a new one-member replica set, then add the others by initial sync or by copying the restored node's files; "you *cannot* restore a single data set to three new `mongod` instances and **then** create a replica set". [4] | EXT |
| SQLite | A copy taken while a transaction is active "might contain some old and some new content, and thus be corrupt"; use the backup API or `VACUUM INTO`. [5] | EXT |
| Redis | The RDB file is safe to copy while running because it is never modified once written and is renamed into place atomically; AOF needs rewrites paused. [6] | EXT |
| FoundationDB | Backup is an inconsistent copy plus a mutation log, combined at restore into a consistent point-in-time version across the whole cluster; restore refuses a non-empty target range. [7] | EXT |
| CockroachDB | A full-cluster restore "can only be run on a destination cluster with no user-created databases or tables". [8] | EXT |
| TigerBeetle | A lost replica data file is never recreated by `format` (it "could cause the cluster to lose committed data"); `recover` rebuilds it from the healthy cluster. [9] | EXT |

Ideas taken (no system adopted or embedded):

1. **Copy only what is consistent.** A stopped directory (PostgreSQL), or an immutable file (Redis). A live copy of
   files that change is not a backup (PostgreSQL, SQLite). SNC's WAL, superblock and checkpoint parts change in place
   while serving, and AFR-R-53 showed a stale part body can pass recovery, so a live copy is not one [INF].
2. **Restore is a fork with a new identity.** PostgreSQL's timeline, etcd's new cluster and member IDs, MongoDB's
   dropped `local`. SNC already has the identity: the history ID (T2).
3. **Restore onto one node, rebuild the rest from it.** MongoDB and etcd; TigerBeetle's rule that a replica is rebuilt
   from the cluster, not from a blank or old file. SNC's equivalent is `--seed-from`.
4. **Cross-shard consistency needs a cut.** FoundationDB and CockroachDB restore whole clusters to one version. SNC has
   no global version, so a per-group copy cannot restore a multi-group cluster consistently [INF].

## 4. Design

### 4.1 Backup (BR-1)

1. Pick the copy's source: in a pair, the **standby** (the primary keeps serving, degraded for the copy's duration, as
   during any standby restart), and only while the primary reports it in sync (`STATUS` `degraded=0`): a refused or
   lagging standby holds an older or another history. A standalone node is stopped for the copy.
2. Stop it cleanly (`SIGTERM`), wait for exit.
3. Copy the **whole** data directory (every file: `superblock.a`, `superblock.b`, `wal/`, checkpoints, `history`,
   `role`, `lease_authority`, `placement`, `node`), stopped, into a new or dedicated staging directory:
   `cp -a --reflink=never DIR STAGE` or `rsync -a DIR/ STAGE/`. The two-pass `rsync` of [1] is allowed only as: pass
   one `rsync -a DIR/ STAGE/` while running, pass two after the stop `rsync -a --checksum --delete DIR/ STAGE/` into
   the same dedicated stage. `--delete` is required: checkpoints and reclaimed WAL segments present at pass one are
   gone at the stop, and without it the stage keeps them (P1); with it the stage equals the stopped tree (P2). Only
   the second, stopped pass counts.
4. Start it again; a standby catches up as after any restart.
5. Record with the copy: the time, the space UUID and the history ID (`od -An -tx1 -j8 -N16 DIR/history`), so a restore
   can say what it rolled back to.
6. Back up witness state files too, but only as **evidence for refound**: they are never put back in place (T5).

Out of contract: any copy of a running directory; any partial copy; file-system, volume or VM snapshots (FS-3,
already decided).

Restoring onto XFS: `cp` may reflink (shared extents), and a fresh copy may lay the superblock files out differently;
the superblock placement check (D-P1..D-P4, #640) then refuses the start. That fails closed. Copy with
`cp --reflink=never` or `rsync`, and if the check still refuses, restore onto ext4 or reseed [FACT-RUN by Duet on
`6e57701a`: `cp -a --reflink=never` 3/3 PASS on XFS and ext4, plain `cp -a` on XFS refused for shared extents;
`rsync` not run].

### 4.2 Restore (BR-2)

Restore is a declared disaster-recovery step: use it only when no member of the group holds the data you want. If one
does, reseed from it instead (no rollback at all).

1. **Check the lease authority first, before any directory is replaced or cleared** (Codex HOLD item 1). If the
   witnesses that are the authority are running on their original state and answer the ID the nodes pin
   (`snc_ctl --control ... lease-authority`), go on. If the authority was lost or must itself be restored, run
   **refound** now (T5), while every existing node directory is still in place: they are its evidence for the floor
   (`AFR_AUTHORITY_REFOUND.md`). If the newest authority state and every directory holding a grant newer than the
   copy are gone, no restore keeps the no-reuse promise: IDs whose only evidence is lost are outside the supported
   history (RF-2), and the restore proceeds only as a stated exception. Never put back a witness state file.
2. Stop every member of the group.
3. On one node, replace the data directory with the copy (whole directory, never merged into an existing one).
4. **Delete `DIR/history`.** This is the declaration: the next start forks a new history ID (T2).
5. Start that node as the group's primary. From a standby's copy, start without `--standby` (offline promotion, R3;
   under `--control` it runs the barrier of `MIGRATION_FAIL_CLOSED.md` 5a and needs the control plane). Under witness
   HA this works only if no failover happened since the copy (H1), and the start then needs
   `--resume-single-copy <term>` with the record's term, since step 6 clears the standby. Otherwise the node refuses
   to start (exit 6) and serves nothing (H2), which is why witness HA is outside BR-3 for now.
6. Every other member: clear its directory and start it with `--seed-from` (they would be refused anyway: R2c).

What the operator accepts: every write acknowledged after the copy is gone; objects created after it are gone and
their IDs are never minted again (T1, under step 1's condition); objects deleted after it come back. SNC says so in the log ("new history") and
nowhere else; clients get no signal (section 6, O-3).

Why it is safe [INF, with the runs above]:

| Hazard | Closed by |
|---|---|
| an ID minted again | T1: a fresh block above every grant, from a current authority (step 1); a lost or rolled-back authority is refounded first with the directories as evidence (T5); without covering evidence, RF-2 (no promise) |
| a pre-restore standby mixing two histories (AFR-R-55) | the fork: admission compares history IDs before any LSN (T3), R2c |
| two restores of the same backup on two nodes | each fork draws its own random ID; neither admits the other |
| a stale node from before the restore rejoining later | its history differs; refused until reseeded (AFR-R-33 rules unchanged) |
| a newer primary at a higher HA term (witness HA) | the witnesses fence the restored node (H2); witness HA is outside BR-3 |

### 4.3 Scope (BR-3)

In contract: a standalone node, or a static pair (`--replica-of --replica-timeout-ms 0`, no witness HA; PL-6/B). Out of contract for now: a
witness-HA group (H1 works, H2 fails closed with no way back; widening needs a witness-side procedure and cody's
yes), and restoring one group of a multi-group `--control` cluster. Cross-group transfers, settles and forgets, and slot moves after the copy,
would be rolled back on one side only (`CLUSTER.md` "Follow-ups between nodes", `MIGRATION.md`) [INF, not run]. A
consistent multi-group restore needs one cut across groups (idea 4), which SNC does not have. The `links_generation`
file of a restored directory would also be behind its peers' view (`CROSS_NODE_EXCHANGE_DESIGN.md`, rev 4 note on
`--links-generation-min`).

## 5. What this changes in the contract (after BR-1..BR-3)

- `AFR_001_DURABILITY_CONTRACT.md` 2.7: the "Plain copies" paragraph becomes a row: a stopped whole-directory copy,
  restored by the declared procedure, is in contract with the stated rollback; every other copy or put-back is out of
  contract and undetected (BR-4).
- Section 3, "sole copy": the restore from outside SNC names this procedure.
- `SNC_GUARANTEES.md` 13: AFR-R-55 gets its fix column (procedure step 4) and stays open for undeclared put-backs.

## 6. Open items

- **O-1 witness HA groups [run, H1 and H2].** H1 (no failover since the copy) works; H2 (a failover since) fails
  closed: the witnesses' `ha/G` record names the other node at a newer term and the restored node withdraws. Making
  H2 restorable needs a declared witness-side step (re-promote the restored node to a new term), in the spirit of
  refound; not designed here. Until then witness-HA groups stay outside BR-3.
- **O-2 undeclared put-back (BR-4).** R1 and R2b are silent. A detector needs a record outside the directory: for
  example the authority keeping, per node, the last block it granted, compared at start with the directory's
  `lease_hi` (a wire and witness-state change; one start per block keeps it cheap) [HYP]. Prior art does not detect
  it either: PostgreSQL, etcd and MongoDB rely on the operator's declared restore [EXT, by absence in 1-4].
- **O-3 client signal.** A restore is a rollback clients cannot see. Exposing the history ID in admin `STATUS` would
  let an operator or client notice a fork [HYP]; not proposed now.
- **O-4 online backup without a standby.** A standalone node must stop for its copy. A later "seed to a directory"
  (the `--seed-from` path writing a stopped standby directory) would be the `pg_basebackup` / `etcdctl snapshot save`
  analogue [HYP]; not needed for a pair.
- **O-5 the rule rests on one manual step (Duet N-1).** A `history` file damaged by accident also forks (T2): safe
  direction. A copy restored **without** deleting it behaves exactly as today: R2b, silently. That is the residual
  AFR-R-55 records, and BR-2 makes such a put-back out of contract rather than safe. An `snc_ctl` command instead of
  `rm` would add a log line and a stopped-node check but is just as easy to forget; only detection (BR-4) removes the
  risk. KISS says no command yet.

## 7. Decisions for cody

| ID | Question | Recommendation |
|---|---|---|
| **BR-1** | Is the supported backup an exact copy of a **stopped** node's whole data directory (standby in a pair) into a dedicated stage (two-pass `rsync` only with `--delete` on the stopped pass), with every copy of a running directory out of contract? | **Yes.** Matches PostgreSQL's file-system rule; no code. |
| **BR-2** | Is the supported restore the declared procedure of 4.2 (authority checked or refounded first, one node, delete `history`, start as primary, reseed the rest), with any put-back without step 4 out of contract, and no-reuse promised only under step 1's condition? | **Yes.** It uses the fork that already exists (R2c) and closes AFR-R-55 for declared restores. A forgotten step 4 is undetected (O-5). |
| **BR-3** | Is scope a standalone node or a static pair, with witness-HA groups (H2 fails closed) and multi-group clusters out of contract until each has its own procedure? | **Yes.** |
| **BR-4** | Build an undeclared put-back detector now (O-2)? | **No, defer.** Wire and witness-state change for a case prior art also leaves to the operator; AFR-R-55 stays open for it. |
| **BR-5** | After Codex and Duet: write the procedure into the operator docs and contract (section 5), and add `restore_today.py` R2c/R3 and `ha_restore.py` H1/H2 as CI tests? | **Yes.** Docs and tests; no engine change. |

## 8. Reproducer

`python3 experiments/afr_backup_restore/restore_today.py BUILD_DIR` (about 30 s; exits 1 if any outcome in section 2
changes). `python3 experiments/afr_backup_restore/ha_restore.py BUILD_DIR` (about 60 s; H1, H2).
`python3 experiments/afr_backup_restore/rsync_two_pass.py BUILD_DIR` (about 20 s; P1, P2; needs `rsync`). Need `snc_server`,
`snc_witness`, `snc_ctl` built; both remove their temporary directories.

## 9. Revisions

- **Decision and BR-5** (2026-12-26): cody's "Yes." recorded in `docs/handoff/BR_Owner_Decision.md`. Duet's BR-2
  suggestion run before adoption, `experiments/afr_backup_restore/stage_no_history.py` (3/3 identical): S1 a
  standalone stage without `history` put back forks and serves the copy; S2 the primary's stage put back over the
  AFR-R-55 setup with no separate delete step forks and the standby is refused; S3 a standby's stage started as
  primary forks and serves the copy; S4 a standby's stage started as a standby refuses ("no history file ...
  reseed"). Adopted. CI: `tests/test_backup_restore.py` R2c, R3 (with step 1's authority check), S4, H1, H2 (H2 an
  expected refusal).
- **Revision 2** (Duet FINDINGS at `6e57701a`, Duet `cb668b6`): F-1 BR-3 narrowed to standalone and static pair;
  witness-HA restore run (H1 works, H2 fails closed), O-1 updated. N-1 the manual-step risk stated in O-5 and BR-2.
  N-2 verified in code (T6): the restored directory holds the authority's ID, not its state. Duet's XFS runs
  (`cp -a --reflink=never` 3/3 PASS on XFS and ext4; plain `cp -a` on XFS FAIL, shared extents) confirm 4.1's note.
- **Revision 3** (Codex HOLD at `1410a4de`, comment 8078635039): (1) the no-reuse promise is conditional on a current
  authority or refound with covering evidence (RF-2 otherwise), and the authority check / refound is now step 1,
  before any directory is replaced or cleared, since those directories are refound's evidence. (2) two-pass `rsync`
  requires `--delete` into a dedicated stage; run P1/P2 (`rsync_two_pass.py`, 3/3 identical,
  `output_rsync_1410a4de.txt`): without `--delete` a checkpoint directory present at pass one and gone at the stop
  survives in the stage; with it the stage equals the stopped tree and the restored copy starts and serves the last
  acknowledged deposit. Whether a stage with such leftovers would start was not run; it is out of contract either way.

## References

1. PostgreSQL 17, "File System Level Backup", https://www.postgresql.org/docs/17/backup-file.html
2. PostgreSQL 17, "Continuous Archiving and Point-in-Time Recovery", 25.3.6 Timelines, https://www.postgresql.org/docs/17/continuous-archiving.html
3. etcd v3.5, "Disaster recovery", https://etcd.io/docs/v3.5/op-guide/recovery/
4. MongoDB Manual, "Restore a Replica Set from MongoDB Backups", https://www.mongodb.com/docs/manual/tutorial/restore-replica-set-from-backup/
5. SQLite, "How To Corrupt An SQLite Database File", 1.2, https://sqlite.org/howtocorrupt.html
6. Redis, "Redis persistence", Backing up Redis data, https://redis.io/docs/latest/operate/oss_and_stack/management/persistence/
7. FoundationDB, "Backup, Restore, and Replication for Disaster Recovery", https://apple.github.io/foundationdb/backups.html
8. CockroachDB v25.3, "RESTORE", https://docs.cockroachlabs.com/docs/v25.3/restore
9. TigerBeetle, "Recovering", https://docs.tigerbeetle.com/operating/recovering/
