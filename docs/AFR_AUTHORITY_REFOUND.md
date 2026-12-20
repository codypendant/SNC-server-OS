# Restored lease authority: come back as a new authority (design, AFR-R-34, AFR-R-19)

Status: **PROPOSED, docs only.** No engine, witness, wire or format code is authorized; any build needs cody's
explicit yes. Follows `docs/AFR_WITNESS_RESTORE.md` (PR 463, merged `a047df32`), whose section 6 found that no option
F-0..F-4 closes the gap. AFR-G-01 stays PARTIAL; AFR-R-19 stays UNRESOLVED until a design is accepted and built.
Revision 1 (revision 0 broken by two reviewers, section 11). Base: `main` at `c4fa99c`. Labels: FACT-SRC (read in code here), EXT (outside source, cited), INF (inference), HYP
(untested idea).

Owner rule checked against (cody): an issued ObjectID never identifies a different object under any supported recovery
or failover history.

## 1. Recommendation in one paragraph

A restored lease authority is a **new authority**. Restoring any witness's state becomes a supported history only
through a declared procedure, **refound**, run before the restored witnesses answer anything: the operator reads the
lease high-water of every directory and live in-memory node of every space the authority serves, sets every witness's
state to one copy, and starts every witness with the old authority ID and that floor `F`. Flagged witnesses accept,
learn and report only leases values with a fresh ID and `next >= F`, so the first round chooses `next max(N, F) id
NEW`. Every existing directory then refuses the restored authority, through identity checks it already has, until the
operator rebinds it with `OLD:NEW@F`; a rebind is accepted only if the directory's own high-water is at or below `F`.
A restore nobody declares, or declares after the restored witnesses have served, stays out of contract: section 3
shows that no rule inside the restored state can see it. The witness set's HA and placement machines roll back too;
they stay out of contract (R3), so this closes the ID part of a restore, not the whole of it.

What it closes, what it does not, and its costs are in sections 4 to 6. No data wire or persistent-format change.

## 2. Prior art (primary sources, own words; ideas only, nothing adopted)

Asked of each: how does the system learn it was restored, and what keeps the restored allocator from handing out what
it already handed out?

| System | Learns it was restored by | Then | Source |
|---|---|---|---|
| Active Directory, one DC | VM-GenerationID from the hypervisor differs from the value in its database; without it, partners see its update numbers go backwards (USN rollback quarantine) | resets its invocation ID (new identity) and discards its RID pool | EXT [AD-V] |
| Active Directory, forest recovery | operator declares it (the recovery procedure) | raises the RID allocation mark by 100,000, a margin the page does not derive; invalidates each restored DC's pool | EXT [AD-F] |
| TiKV PD, `pd-recover` | operator declares it | requires `-alloc-id` larger than any ID allocated, read from the old leader's logs or monitoring | EXT [PD-R] |
| TiKV PD, TSO | not a restore case: each leader persists an upper bound (now + 3 s) before issuing; a new leader starts above the saved bound | allocator never issues past what is saved, so a crash cannot roll it back | EXT [PD-T] |
| etcd | operator declares it (`etcdutl snapshot restore`) | restore overwrites member ID and cluster ID so restored members cannot join the old cluster; `--bump-revision` adds an operator-chosen margin (example: 1,000,000,000 for a week-old snapshot at under 1,500 writes/s); `--mark-compacted` ends every watch | EXT [ETCD] |
| PostgreSQL PITR | end of archive recovery (declared by the recovery itself) | new timeline ID, part of every WAL file name, so the new history never overwrites the old one; history file records the branch point | EXT [PG] |
| Oracle | `OPEN RESETLOGS` after incomplete recovery (declared) | new incarnation; redo is applied only when its RESETLOGS SCN and timestamp match, so logs of the abandoned history are "orphaned" | EXT [ORA] |
| Elasticsearch | operator runs `elasticsearch-node unsafe-bootstrap` / `detach-cluster` | new cluster UUID; "every node records the UUID of its cluster and refuses to join a cluster with a different UUID"; warns of arbitrary data loss | EXT [ES] |
| CockroachDB | not detected; a store records the ID of the cluster its data came from | a store from another cluster is refused; the fix is a new store directory | EXT [CRDB] |
| MongoDB | operator declares it (restore procedure) | drop the `local` database and `rs.initiate()` a new replica set | EXT [MDB] |
| Raft (raft-dev thread) | not detectable from the restored node | consensus: a node that lost state or was restored from backup must come back under a new server ID through a membership change; keep the node ID out of backups so a restore cannot present it | EXT [RAFT] |
| Kafka KRaft (KIP-853) | directory ID generated once by `kafka-storage format` | a different directory ID is a new voter; covers a wiped disk, not a restored one (INF) | EXT [KIP] |
| TigerBeetle | operator declares a lost data file | must use `tigerbeetle recover`, never `format`: a fresh replica does not know the promises its lost file made; it rejoins and state-syncs only while the cluster is healthy | EXT [TB] |
| Paxos Made Live (Chubby) | a marker in GFS tells "my disk was wiped" from "I am new"; checksums catch changed files | rebuilds as a non-voting member until it sees one complete instance that started after it began rebuilding. Footnote: a file rolled back to an older state is **not** detected | EXT [PML] |
| ROTE (SGX rollback protection) | a restarted enclave asks its group for its counter (kept in the others' memory) and halts if the value is not the one it unsealed | "the only way to violate data integrity is to reset the entire group"; more than `u` platforms restarting at once halts the system | EXT [ROTE] |
| Ceph monitor rebuild | operator declares it | rebuilds the monitor store from the osdmaps every OSD holds (gather from every holder); custom config and auth entries are lost | EXT [CEPH] |
| Snowflake IDs | clock reading below the last one used | refuses to generate IDs until the clock passes it | EXT [SNOW] |
| Linux vmgenid | kernel driver sees the generation ID change | today feeds the RNG; a userspace uevent was proposed, reverted and re-proposed; Graf says it signals clones, not rollbacks or migrations | EXT [VMG]; whether a stable userspace interface exists today is UNRESOLVED |

Patterns (INF from the table):

1. **Nobody detects a restore from inside the restored state.** Detection uses an outside signal (hypervisor ID,
   partners' high-water, a group's memory) or an operator declaration. PML says outright that rollback is not detected.
2. **A declared restore comes back as a new identity** (AD invocation ID, etcd cluster ID, PostgreSQL timeline,
   Oracle incarnation, Elasticsearch cluster UUID, Raft server ID, MongoDB new set). Everything that knew the old
   identity then refuses, or must be re-admitted deliberately.
3. **An allocator restored behind is moved past what it issued** by a margin (AD 100,000; etcd bump; PD `-alloc-id`)
   or by gathering from every holder (Ceph). Margins are judgement; gathering misses holders that are gone.
4. Systems that never restore an allocator keep it monotone by persisting an upper bound before issuing (PD TSO) or by
   refusing to run backwards (Snowflake). These need a monotone outside source (a clock) and do not survive a restore
   of the saved bound.

The design below takes 2 and 3 (gather, not margin) and adds a check on the holders that 3 misses.

## 3. Why a witness cannot know it was restored (INF, the argument that fixes the scope)

Let history H1 be: the authority's three witnesses were restored to a copy C and restarted, and a requester R that
holds no evidence above `C.next` asks for a block. Let history H2 be: the authority never issued anything after C,
all three witnesses restarted (a power loss), and R asks. In H1 and H2 every byte the witnesses and R can read is the
same: the state files, R's directory, the messages. A deterministic rule that issues in H2 must issue the same block
in H1. Refusing in both makes every whole-authority restart a halt. So a rule that closes undeclared full restore must
use something outside that set: a clock (F-4, rejected as a closure by Codex), a hypervisor signal (not available in
general, section 2), other directories (F-2, misses stopped and lost ones), or a declaration.

Partial restores are different. A1 is a full restore; A3 and A5 restore a majority while the newest witness is down.
Those are closable without a declaration only at the cost of treating **every** witness start as a possibly restored
start (section 7, K3): PML's non-voting rebuild, made automatic. That halts the authority when a majority restarts at
once, which is H2. Section 7 states that cost; this design does not take it.

## 4. Design

### 4.1 Witness (`tools/snc_witness.cpp`, `tools/paxos.h`)

Two start flags, no new request, no change to the leases value's text:

- `--restored-from OLD` (hex authority ID) and `--lease-floor F` (decimal), always together.
- **Valid value.** While flagged, a leases value is valid only if its ID is neither `OLD` nor 0 and its `next >= F`.
  Today's proposer gives an empty or pre-identity base a fresh ID at its own `N` (FACT-SRC `snc_witness.cpp:279-283`,
  blocks from 2^32 for an empty body): that value has ID != `OLD` but `next < F`, so the floor check, not the ID
  check, is what refuses it.
- **Acceptor.** Refuses ACCEPT of an invalid leases value (other machines untouched), and never learns one: a PREPARE
  base and a COMMIT that carry an invalid leases value are ignored for that machine (FACT-SRC: today both learn
  without a check, `paxos.h:154-156`, `:170-171`). READ answers it with no leases value rather than an invalid one.
- **Proposer.** When the newest valid value it can read is missing, it proposes `next max(N, F) id NEW by TAG` at a
  fresh version, `N` the highest `next` any reply reported, `NEW` a fresh random nonzero ID (`fresh_id`,
  `snc_witness.cpp:275`).
- **Reset at start.** A flagged witness drops its leases promise and accepted value at start. That is a change to
  acceptor state and is safe only because step 3 below resets **every** member from one copy and flags every member,
  so no acceptor relies on another's dropped promise; it is proof obligation P-1 for the build (same shape as
  `PAXOS_BALLOTS.md` section 7). Without it, an accepted but unchosen OLD value in the copy makes every proposal adopt
  it and the flagged acceptors refuse it forever: fail-closed, but the procedure never finishes (review finding).
- **Flags are removed after the refound** (step 6). A later restore is a new declaration with a newly gathered `F`;
  leaving the old flags in place would let a second restore of the same copy refound at the old `F`, below blocks
  issued under `NEW` (review finding, corrected from revision 0).

An old binary refuses the unknown flag at start with exit 2 (FACT-SRC `snc_witness.cpp:680`), so a mixed-version set
cannot silently run unflagged.

### 4.2 Node (`src/core/engine.cpp`, `tools/snc_server.cpp`)

One start flag, `--rebind-authority OLD:NEW@F`, at the two places a start or promotion accepts an authority against
its own record: `take_lease_block` (`engine.cpp:2315-2320`) and the L1-E record (`:1129-1141`). A directory whose
recorded authority is `OLD` accepts `NEW` once, if and only if its own high-water is `<= F`, and records `NEW`
(superblock `lease_authority` and the standby's `lease_authority` file, both existing). Above `F` it refuses for good:
"this directory used leases above the refound floor". Slot moves are not a rebind site: they stay refused by the N4
compare (`engine.cpp:2033`, `:2046`, `:2117`) until both sides have restarted rebound.

**High-water** (exclusive, as `lease_hi` and `next_lease` are, `engine.cpp:1293-1297`) = the maximum of the
superblock's `lease_hi` and `next_lease` and, for every record with lease `>= 2^32` in the active checkpoint and in
every surviving WAL segment, **lease + 1**. A record's lease is inclusive (`engine.cpp:299`); taking it unchanged would
let `F` equal a used lease. This is a new max-scan that always runs: `refuse_held_block` (`engine.cpp:294-320`) only
answers yes or no, and only when the superblock shows no block.

**Pairs.** The seed and replication handshakes compare configured authority IDs (`seed.cpp:152-153`,
`replication.cpp:525-526`). Both members of a pair must restart rebound with `--lease-authority NEW`; a rebound
standby and an unrebound running primary do not replicate (fails closed, availability cost).

Why the floor check and not only today's "block below one this directory used": a directory with high-water `E > F`
would refuse blocks until the authority passes `E`, then accept, but by then `[F, E)` has gone to other spaces under
`NEW`, the same lineage after the rebind, so N4/N4b would let a slot move carry one ID both ways.

### 4.3 Tool (`tools/snc_ctl.cpp`)

`snc_ctl high-water DIR`: read-only; prints the recorded authority and the high-water of 4.2. Also needed: the `next`
in each witness state file (read from the file; the leases line is text), and `snc_ctl ... lease-authority` (exists,
`snc_ctl.cpp:145`) to read `NEW`.

### 4.4 Procedure (refound)

Precondition: **no witness has answered a leases request since the restore.** If one has (for example the restore was
noticed only through a node refusal, R2), blocks may already overlap: a directory records only its latest block
(`engine.cpp:1291-1294`) and a seed copies only `next_lease` (`seed.cpp:316`), so the overlap cannot be found
afterwards. Such a history is not made supported by a refound; the spaces that started or promoted after the restore
are outside the contract (R2).

1. Stop every witness of the authority.
2. Stop every in-memory node that holds a block (they have no directory to read; R4).
3. Read `F` = the maximum of: `snc_ctl high-water` of every directory of every space this authority serves (primaries,
   standbys, directories that never took a block, stopped ones), and the `next` of every witness state file that
   still exists (a newer, unrestored copy included). Running durable nodes may stay up: a node takes blocks only at a
   start (`engine.cpp:1291`), a promotion (`:1677`) or an in-memory start (`:793`), and none can be served while the
   witnesses are down.
4. Overwrite every witness's state with the **same** copy. A newer copy on one member must not stay in place: a
   member ahead of the others would teach them its OLD value (review finding 2; FACT-SRC `paxos.h:232`, `read_latest`
   keeps the highest version).
5. Start every witness with `--restored-from OLD --lease-floor F`, the same `F` on all. Read `NEW` with
   `snc_ctl lease-authority`; every member must report the same `NEW` before step 6.
6. Remove the flags from the witnesses' configuration (they take effect at the next restart).
7. Running durable nodes keep running on the blocks they hold. Each directory that must start or be promoted is
   restarted once with `--rebind-authority OLD:NEW@F --lease-authority NEW`, both members of a pair together. New
   directories and new spaces use `NEW` directly.

## 5. What it closes, case by case (against `AFR_WITNESS_RESTORE.md` section 1; INF until built and run)

All rows assume the precondition of 4.4 and a witness set that serves leases only, or accept R3 for the rest.

| Case | Today | With refound declared |
|---|---|---|
| A1, A3, A5 (restored majority answers) | reissues under the same ID | every member reset to one copy and flagged: no invalid value can be accepted or learned; the first round chooses `NEW` at `max(N, F)` |
| N1 primary restarts | refused | refused (identity) until rebind; rebind passes (its high-water is in `F`); blocks `>= F` |
| N2 async standby missed creates, promoted | **reissues 8/8** | refused (identity: the standby's L1-E record names `OLD`). Rebind passes its own check, and the old primary's directory was read in step 3, so `F` is above the old primary's blocks: no reissue. **R1** if the old primary's directory is gone |
| N3 sync standby promoted | refused | refused until rebind; passes |
| N4a, N4b second space, same authority | **reissues 8/8** | its existing directory refuses (identity); a new space is a new lineage under `NEW`, issued `>= F`, disjoint from every lease counted in `F` |
| N5 static in-memory cluster group | block reissued | stopped in step 2 (R4); a durable static cluster names its authority (`engine.cpp:784`) and is refused until rebind |
| `--control` cluster | (not run) | leases part as above; placement and HA roll back with the witnesses, **not covered** (R3) |
| Directory not read in step 3, comes back later | (n/a) | refused by identity; rebind refused for good if its high-water `> F`; if `<= F` its leases are all `< F` and `NEW` issues only `>= F` |
| Restored copy older than the authority's first round (empty or pre-identity base) | (n/a) | the proposer's fresh ID would start at `N` or 2^32; refused by the `next >= F` check (review finding 1) |

## 6. Residual limits (stated, not closed)

- **R1, evidence that no longer exists.** IDs issued after the restored copy whose only durable evidence is gone are
  not in `F`, and may be issued again under `NEW`: a directory lost for good (its async standby and any group it moved
  slots to hold some of its records and are read in step 3, but not records it never sent); and moved-in objects that
  were deleted, checkpointed out and whose WAL was reclaimed, since a primary's checkpoint does not raise `next_lease`
  to what it has seen (`engine.cpp:1847`, standbys only). AD and etcd cover this kind of gap with a margin; Ceph does
  not cover it. The procedure can add a margin to `F` (blocks start at 2^32, the cap is 2^56), but none is derived,
  so it stays a limit. UNRESOLVED.
- **R2, undeclared or late-declared restore.** Out of contract, as F-0 (section 3), and so is a refound after the
  restored witnesses served a leases request (4.4 precondition). The node refusals that exist today ("block below one
  this directory used", N1/N3) are the only production signal; the runbook treats one as an incident, not as a cue to
  refound and carry on. A live VM revert that keeps the witness processes running is undeclared by nature.
- **R3, the other machines on the same witnesses.** A pair takes its leases from its HA witnesses by default
  (`snc_server.cpp:827`), and those also hold `ha/<group>` (`snc_witness.cpp:148-152`); a `--control` set also holds
  placement. Step 4 rolls those back too: HA terms, degrade grants, slot ownership and committed moves. This design
  does not cover them; they stay out of contract until AFR-D-13 (`PAXOS_BALLOTS.md` section 7) is built. A restored HA
  machine that promotes at step 5 fails closed on identity (the standby is still bound to `OLD`), but it can cause an
  outage.
- **R4, in-memory nodes with blocks.** Stopped in step 2; their acknowledged IDs are not in `F` and may be issued again
  to a new space. Unchanged from `AFR_WITNESS_RESTORE.md` section 7.
- **R5, rebind names the wrong `OLD`.** A directory of another lineage rebound into `NEW` merges two lineages when its
  leases are below `F`. Operator error, not detected.
- **R6, random ID collision.** `NEW` is 64 random bits, the same assumption every authority ID makes today.
- **Cost.** After a refound every existing directory needs one rebind restart, pair members together, before it can
  start or be promoted; a promotion in that window fails closed. Step 3 reads every directory: the WAL scan cost
  measured for N2 (0.83 s for 400k records) applies per directory.

## 7. Alternatives weighed (and broken)

- **Same identity, declared jump (F-3 / AD / PD style).** Simpler (no rebind), but a directory not read in step 2
  comes back, refuses blocks only while they are below its own evidence, then joins the lineage after `[F, E)` went to
  other spaces: silent overlap across spaces of one lineage. The new identity is what forces every old directory
  through a gate that compares its evidence with `F`.
- **New identity without a floor** (the coordinator's starting direction, taken literally). Fail-closed for every old
  directory, but nothing safe to rebind them to: any rebind needs a lower bound on the new issue point, which is `F`.
- **New identity on a disjoint lease region** (high bits of the 56-bit lease). Needs to know the region is unused; a
  second restore from the same copy picks the same region. Broken by repeated restores; no gain over `F`.
- **K3: every witness start is a recovering start** (PML / F-1 made automatic, ROTE's halt). Closes undeclared
  restores that need a restart (A3, A5, file and powered-off VM restores) for all machines, not just leases. Cost: a
  simultaneous restart of a majority (a lab power loss) halts the authority until an operator declares it, and the
  declaration "this was a crash" is unverifiable. Belongs to AFR-D-13, not here. Recommendation: not now.
- **F-2 requester high-water, F-4 clock floor.** As in `AFR_WITNESS_RESTORE.md` section 6: F-2 misses stopped
  holders (here they are refused instead), F-4 is a mitigation.
- **VM generation ID.** Only VM clones and snapshot reverts, only where the hypervisor exposes it, and no settled Linux
  userspace interface (section 2). Not a basis for a contract.

## 8. Wire and format

- Persistent formats: **none**. The leases value keeps its text form; the node rewrites existing fields only.
- Data wire, replication wire, Paxos wire: **none**. The witness acceptor refuses some ACCEPTs with an existing reply.
- Command-line: two witness flags, one `snc_server` flag, one `snc_ctl` subcommand.
- Witness state: no new line type. A flagged start drops the leases machine's promise and accepted value (an edit of
  existing state, proof obligation P-1), and never learns an invalid leases value.
- Code: a per-machine value check in `paxos.h` on ACCEPT, PREPARE bases, COMMIT and READ; the proposer change in
  `leases()`; the rebind at two node check sites; a new high-water max-scan and its `snc_ctl` command.

## 9. Owner decisions (cody), each separate

- **RF-1** Make a declared restore of a lease authority's state a **supported** history for ObjectID uniqueness through
  refound (section 4.4), under its precondition (declared before any leases request is served); undeclared or late
  restore stays out of contract (R2); the HA and placement machines on the same witnesses stay out of contract until
  AFR-D-13 (R3). Recommendation: **yes**.
- **RF-2** Accept R1 as a stated limit: IDs whose only evidence is gone (a directory lost for good, reclaimed moved-in
  objects) are outside the supported history, with no margin claimed. Recommendation: **yes**, with the AFR-R-19 row
  saying so. Alternative: a fixed margin on `F`, recorded as judgement, not proof.
- **RF-3** K3 (every witness start is a recovering start, halting on a simultaneous majority restart). Recommendation:
  **no for now**; decide it with AFR-D-13.
- **RF-4** Build authorization for section 4 (witness flags, node rebind, `snc_ctl high-water`) and the acceptance tests
  in section 10. Recommendation: after Codex and Duet review this design; needs cody's explicit yes.

## 10. Tests the build would have to pass (proposed)

`experiments/afr_witness_restore/restore_reissue.py` grows a refound mode; every case must refuse or issue `>= F`:

- T1 A1/A3/A5 with all witnesses flagged: first round chooses a new ID at `max(N, F)`; zero blocks under `OLD`.
- T2 Only one of three flagged: the run shows a block under `OLD` can still be chosen (documents the majority rule).
- T3 N2 with the old primary's directory read: zero reissued; with it deliberately left out: reissue reproduced (R1).
- T4 N4a, N4b, N5: refused before rebind; after rebind blocks `>= F`; a new space's IDs disjoint from every lease `< F`.
- T5 A directory with high-water `> F`: rebind refused; `<= F`: accepted; mutant that skips the floor check is caught.
- T6 Restart a flagged witness after the refound: no further ID change. Restore the same copy again with the old flags
  left in place: shows the overlap that step 6 prevents.
- T8 Restored copy with an empty and with a pre-identity leases body: no block below `F`.
- T9 One member left on a newer copy (step 4 skipped): shows the members learning OLD again (documents step 4).
- T10 Copy holding an accepted but unchosen OLD value: the reset at start lets the refound finish; without it, stall.
- T11 High-water mutant that takes a record's lease without +1: caught.
- T7 Old witness binary with the new flags: refuses to start.

## 11. Review

Two reviewers (Opus subagents, one on the witness protocol, one on the node side) were told to break revision 0. Both
broke it; every finding is applied above.

- Protocol: (1) an empty or pre-identity restored base got a fresh ID at its own `N` with no floor: now every value
  must have `next >= F`; (2) a member left on a newer copy teaches the others its OLD value through PREPARE bases,
  COMMIT and `read_latest`, which only ACCEPT checked: now flagged witnesses never learn or report an invalid value,
  and step 4 resets every member to one copy; (3) an accepted but unchosen OLD value stalls the procedure: reset at
  start, proof obligation P-1; (4) witnesses with different `F`: same `F` required, and the acceptor checks it;
  (5) in-memory nodes: stopped first; (6) a refound after the witnesses served is not supported; (7) R3 covers plain
  pairs too; (8) line references corrected.
- Node side: (1) the same late-refound break: precondition added; (2) off-by-one, records count as lease + 1, and a new
  max-scan replaces the claim that `refuse_held_block` computes it; (3) in-memory nodes; (4) handshakes compare
  configured IDs, so pairs restart together; (5) the "later restore refused" claim was wrong: flags are removed after
  the refound; (6) `--control` not covered; (7) R1 narrowed and widened; (8) slot moves are not a rebind site.
- Could not break (both): two flagged proposers racing; LATE replies; re-minting inside a directory's own lease after
  a restart (every start and promotion takes a fresh block); a directory restored from its own backup after the rebind;
  seeds from rebound or unrebound primaries (mismatch fails closed); a promotion racing the rebind; counter-mode
  leases (below 2^32, `NEW` issues from `F >= 2^32`); a directory above `F` (refused for good).

Codex and Duet review next (`docs/handoff/REVIEW_QUEUE.md`).

## Sources

- [AD-V] Microsoft Learn, "Virtualized domain controller architecture",
  https://learn.microsoft.com/en-us/windows-server/identity/ad-ds/get-started/virtual-dc/virtualized-domain-controller-architecture
- [AD-F] Microsoft Learn, "AD Forest Recovery - Raise the value of available RID pools",
  https://learn.microsoft.com/en-us/windows-server/identity/ad-ds/manage/forest-recovery-guide/ad-forest-recovery-raise-rid-pool
- [PD-R] PingCAP docs, "PD Recover User Guide" (as cited in `AFR_WITNESS_RESTORE.md` section 5)
- [PD-T] tikv/pd wiki, "Timestamp Oracle", https://gh.r-mj.com/tikv/pd/wiki/Timestamp-Oracle (mirror of the tikv/pd
  GitHub wiki)
- [ETCD] etcd docs, "Disaster recovery", https://etcd.io/docs/v3.7/op-guide/recovery/
- [PG] PostgreSQL 16 docs, 26.3.5 "Timelines", https://www.postgresql.org/docs/16/continuous-archiving.html
- [ORA] Oracle Database Backup and Recovery Advanced User's Guide 10g R2, "Opening the database with RESETLOGS",
  https://www.comp.nus.edu.sg/~oradoc/doc10g/backup.102/b14191/osrecov009.htm (mirror)
- [ES] Elastic, "elasticsearch-node", https://www.elastic.co/guide/en/elasticsearch/reference/master/node-tool.html
- [CRDB] Cockroach Labs, "Troubleshoot cluster setup",
  https://docs.cockroachlabs.com/docs/v25.2/cluster-setup-troubleshooting
- [MDB] MongoDB manual, "Restore a Replica Set from MongoDB Backups",
  https://www.mongodb.com/docs/v8.0/tutorial/restore-replica-set-from-backup/
- [RAFT] raft-dev, "Parallel universe due to amnesia when replacing dead nodes" (Percy, Ongaro, Cobbs, Woodard),
  https://groups.google.com/d/msg/raft-dev/CL1qWP7a_1w/OfHqmbcbIlAJ
- [KIP] Apache Kafka KIP-853 (as cited in `AFR_WITNESS_RESTORE.md` section 5)
- [TB] TigerBeetle docs, "Recovering", https://docs.tigerbeetle.com/operating/recovering/
- [PML] Chandra, Griesemer, Redstone, "Paxos Made Live" (PODC 2007), section on disk corruption,
  https://news.cs.nyu.edu/~jinyang/ds-reading/paxos-live.pdf
- [ROTE] Matetic et al., "ROTE: Rollback Protection for Trusted Execution" (USENIX Security 2017),
  https://discovery.ucl.ac.uk/10182345/1/sec17-matetic.pdf
- [CEPH] Ceph blog, "Recover the Ceph Monitor Store Using OSDs" (2026),
  https://ceph.io/en/news/blog/2026/mon-recovery-from-osds/
- [SNOW] Twitter Snowflake README (archived fork), https://github.com/evan/snowflake
- [VMG] LKML, "vm events, userspace, the vmgenid driver, and the future",
  https://lkml.iu.edu/hypermail/linux/kernel/2409.2/02869.html
