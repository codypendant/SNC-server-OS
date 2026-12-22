# Restored lease authority: come back as a new authority (design, AFR-R-34, AFR-R-19)

Status: **ACCEPTED by owner decision 2026-12-20** (RF-1 yes, RF-2 yes, RF-3 no for now, RF-4 build authorized;
`docs/handoff/REFOUND_RF1_RF4_Owner_Decision.md`). Built in three slices, merged 2026-12-20: PRs 488 (`c9475a4`),
490 (`7a938b9`) and 495 (`b5b2aec`). (Until then this line read "Not built yet".)
For the conditions under which a declared offline restore of the leases machine is supported for ObjectID uniqueness,
see the witness-restore row in `docs/SNC_GUARANTEES.md` (RF-1) and the lost-evidence limit (RF-2).
Build (RF-4), one slice per PR: (1) `snc_ctl witness-state` and `refound-state` (4.1, 4.3), tests T1 (witness side),
T2, T6-T10, T15 in `tests/test_refound_state.py`; (2) in-memory block bounds in `STATUS` and `snc_ctl high-water`;
(3) `--rebind-authority` (tests T5, T11, T12, T16 in `test_lease_authority rebind`; steps 1-7 with a real
node in `test_refound_state procedure`). As built: the rebind leaves a zero superblock record at 0, but the
standby's own start then persists the verified ID in its superblock as on any restart (FACT-RUN), so a verified
standby ends at (`NEW`, `NEW`); a power loss before the file's directory fsync leaves (0, `L`), refused without the
flag and redone with it. Follows `docs/AFR_WITNESS_RESTORE.md` (PR 463, merged `a047df32`), whose section 6 found that no option
F-0..F-4 closes the gap. Section 10's remaining tests (T1 A3, T3, T4, T14 end to end) merged in PR 561 and T13's
second half (`holder`) in PR 566, as `test_refound_state` scenarios, not as a mode of `restore_reissue.py`; with them
every section 10 test passes, so RF-1's condition is met (2026-12-22). Step 2's refusal for a holder that reports no
block is an operator step of the procedure, encoded in that test's procedure; no tool enforces it. AFR-G-01 stays PARTIAL; AFR-R-19 stays UNRESOLVED for undeclared restore (R2)
and the HA and placement machines (R3).
Revision 3b (revision 0 broken by two reviewers; revision 1 HOLD by Codex, FINDINGS by Duet; revision 2 HOLD by Codex; section 11). Base: `main` at `c4fa99c`. Labels: FACT-SRC (read in code here), EXT (outside source, cited), INF (inference), HYP
(untested idea).

Owner rule checked against (cody): an issued ObjectID never identifies a different object under any supported recovery
or failover history.

## 1. Recommendation in one paragraph

A restored lease authority is a **new authority**. Restoring any witness's state becomes a supported history only
through a declared, offline procedure, **refound**, run before the restored witnesses answer anything. With the
witnesses and every node of every space the authority serves stopped, the operator reads a floor `F` and a version
`V` from every directory and every surviving witness state file. An offline tool then rewrites one restored state
file so that the leases machine's chosen value is `next max(N, F) id NEW` at version `V`, with `NEW` a fresh ID and
the leases promise and accepted value cleared, and that one file is installed on every witness. No witness code
changes: the witnesses start as usual and Paxos runs on from a consistent state ahead of every copy. Every existing
directory then refuses `NEW` through identity checks it already has, until the operator restarts it with a rebind
`OLD:NEW@F`, accepted only if the directory's own high-water is at or below `F`. A restore nobody declares, or one
declared after the restored witnesses have served, stays out of contract: section 3 shows that no rule inside the
restored state can see it. The HA and placement machines on the same witnesses roll back too and stay out of contract
(R3), so this closes the ID part of a restore, not the whole of it.

This is etcd's model (section 2): the restore tool rewrites the identity offline before any member serves. No data
wire, Paxos wire or persistent-format change.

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

### 4.1 Witness: no code change; an offline rewrite of one state file

Revision 1 changed the running witness (flags, a per-value filter on every Paxos path, a promise reset at each
flagged start). Codex and Duet broke that reset (a second flagged start forgets an accepted valid value; section 11),
and Codex showed the floor check alone misses a TAKE starting just below `F`. Revision 2 removes all of it: the
running witness is unchanged, and the refound is one offline rewrite, applied once.

`snc_ctl refound-state IN OUT --from B --lineage L --new NEW --floor F --version V` (new, offline, never touches a running
witness):

- Reads `IN` with the witness's own loader rules (`paxos.h:557` onward: any unreadable line refuses), and each leases
  value whole: `next N id X by TAG`, `next N by TAG` (before identities) or empty; any other body is damaged evidence
  and refused, never read in part. `V` must be below 2^63.
- Takes `--from B --lineage L`: `B` the ID in the backup, `L` the former lineage the directories record (4.2,
  "Which `OLD`"). Refuses unless the backup's chosen leases value has ID `B`, `L` is nonzero, and `B` is `L`, or `B`
  is 0 for an empty or pre-identity body (declared, not guessed; review finding 1 of revision 0).
- Refuses unless `F >= 2^32` (`kFirstBlockLease`, `wal_format.h:39`) and is at least the `next` of an accepted leases
  value in `IN`, `V` is greater than the leases chosen version, open instance and accepted version in `IN` (step 3's rule, checked on `IN`),
  `NEW` is nonzero and differs from `L`, and `max(N, F) + 2^32 <= 2^56 - 1` (room for at least one take of the
  largest count a witness accepts, `snc_witness.cpp:268`; otherwise "lease space exhausted").
- Writes `OUT`: every machine copied unchanged except leases, whose chosen value becomes `next max(N, F) id NEW by
  refound` at version `V`, open instance `V + 1`, promise 0, no accepted value. Written and synced the way the witness
  writes its state, then verified by reading it back with the same loader.

Why it is safe (INF, proof obligation P-1 for the build): after step 5 every member holds the byte-identical file. No
member holds a promise or an accepted value for leases, so no earlier ballot constrains any instance above `V`, and
every value any member can learn or adopt was accepted after the refound, from a base whose ID is `NEW` and whose
`next >= F`. A TAKE's block starts at its base's `next` (`snc_witness.cpp:279-285`), so every block is `>= F`. Paxos
itself is unchanged, so no learn path (load, READ, PREPARE base, PROMISE adoption, ACCEPT, COMMIT, local learn,
`paxos.h:141-215`, `:232-242`, `:306-316`, `:408-415`) needs a filter: the state they start from is already the new
one. A member whose file was not replaced holds an older version (`V` is above every copy, step 3) and learns `NEW`
from the others; it cannot teach an older value, because `read_latest` keeps the highest version (`paxos.h:232`).
That covers Duet's D-1 and Codex's item 1 (no reset at any start) and Codex's item 2 (no base below `F` and no other
generation can exist after the rewrite).

### 4.2 Node (`src/core/engine.cpp`, `tools/snc_server.cpp`)

One start flag, `--rebind-authority OLD:NEW@F`, at the two places a start or promotion accepts an authority against
its own record: `take_lease_block` (`engine.cpp:2315-2320`) and the L1-E record (`:1129-1141`). Slot moves are not a
rebind site; they stay refused by the N4 compare (`engine.cpp:2033`, `:2046`, `:2117`) until both sides have
restarted rebound.

With the flag, a start first reads its two records: the superblock's `lease_authority` (0 means **absent**: a fresh
standby's superblock starts at 0, `engine.cpp:1112`, and a verified standby gets only the file, written by the
handshake's `establish`, `replication.cpp:794-798`, `engine.cpp:1146-1149`) and the standby's `lease_authority` file
(missing means absent). Today a start already reads the pair (0, file) as the file's ID (`engine.cpp:1134-1137`).
Then, by the nonzero values present:

- **Any present value other than `L` or `NEW`:** refused (a foreign lineage).
- **No value present** (0, missing): refused by the flag ("no former-lineage record to rebind"). The flag never
  creates verification: such a directory starts, or is refused, exactly as today (N2 `refuse_held_block`, N3 gate).
- **Every present value is `NEW`** (`NEW`, `NEW`), (0, `NEW`), (`NEW`, missing): already rebound; **the flag does
  nothing** and the floor check is skipped. This directory may already hold a `NEW` block ending above `F` (rebound,
  took a block, crashed before readiness), so the old floor no longer applies to it; its own "block below one this
  directory used" check governs as for any `NEW` directory (Codex revision 2 item 2). (0, `NEW`) is also what a
  crash leaves after step 1 below on a verified standby; ordinary startup accepts it too.
- **Some present value is `L`**: (`L`, `L`), (`L`, missing), (0, `L`) for a normally verified standby (Codex revision
  3a), (`L`, `NEW`) or (`NEW`, `L`) after a crash. No `NEW` block can have been taken yet, because a nonzero
  superblock is switched to `NEW` before any take and a zero one is not used for takes (a standby takes no block
  until promotion, which happens after this start). Compute the high-water once; above `F`, refuse ("this directory
  used leases above the refound floor"; for good, reseed only); otherwise rebind, idempotent and crash-safe:

1. If the file names `L`, write it with `NEW` (temp file, fsync, rename, directory fsync, as the file is written
   today).
2. If the superblock names `L`, write the superblock with `NEW` (the normal superblock write). A zero superblock is
   left at 0, as for any verified standby.
3. Continue the start as today; `take_lease_block` and the L1-E check then see `NEW`.

Without the flag, a pair holding both `L` and `NEW` stays refused (`engine.cpp:1134-1135`; fail closed). The
configured `--lease-authority` must be `NEW`. The flag may stay in a unit file after the rebind (it is then a no-op);
removing it is safe once no record names `L`.

**Which `OLD`.** `OLD` in the rebind is the **former lineage** `L`, the nonzero ID the directories record, not the ID
in the restored backup. They differ when the backup predates the authority's first round: its leases body is empty or
pre-identity (ID 0), while the directories record the real `L` (Codex revision 2, T9). The tool takes both (4.1),
step 3 checks that every directory read records only `L` or nothing (0 or no file), and a backup ID other than `L` or
0 is refused.

**High-water** (exclusive, as `lease_hi` and `next_lease` are, `engine.cpp:1293-1297`) = the maximum of the
superblock's `lease_hi` and `next_lease` and, for every record with lease `>= 2^32` in the active checkpoint and in
every surviving WAL segment, **lease + 1** (a record's lease is inclusive, `engine.cpp:299`). It is a new max-scan,
not `refuse_held_block` (`engine.cpp:294-320`, which answers yes or no and only when the superblock shows no block).
It runs only in `snc_ctl high-water` and on a start that carries `--rebind-authority`, never on an ordinary start
(Duet D-3). It reads a stopped directory, so no checkpoint or reclaim runs during the scan (Codex item 3).

**Pairs.** The seed and replication handshakes compare configured authority IDs (`seed.cpp:152-153`,
`replication.cpp:525-526`). Both members of a pair restart rebound with `--lease-authority NEW`.

Why the floor check and not only today's "block below one this directory used": a directory with high-water `E > F`
would refuse blocks until the authority passes `E`, then accept, but by then `[F, E)` has gone to other spaces under
`NEW`, the same lineage after the rebind, so N4/N4b would let a slot move carry one ID both ways.

### 4.3 Tool (`tools/snc_ctl.cpp`)

- `snc_ctl high-water DIR`: read-only, on a stopped directory; prints the recorded authority (superblock and file) and
  the high-water of 4.2.
- `snc_ctl witness-state FILE`: read-only; prints the leases machine's chosen version, `next` and ID, its accepted
  value's version and `next` if any, its open instance, and a hash of the file.
- `snc_ctl refound-state` (4.1).
- Per-member check after start: `LEASES ID` asked of each witness on its own, not `control::lease_authority_id`, which
  returns the first success (`tools/control.h:172-181`; Codex item 1).

### 4.4 Procedure (refound)

Precondition: **no witness has answered a leases request since the restore.** If one has (for example the restore was
noticed only through a node refusal, R2), blocks may already overlap: a directory records only its latest block
(`engine.cpp:1291-1294`) and a seed copies only `next_lease` (`seed.cpp:316`), so the overlap cannot be found
afterwards. A refound does not make that history supported (R2).

1. Stop every witness of the authority.
2. Read the live block of every in-memory node that holds one, then stop **every** node of every space the authority
   serves, durable and in-memory. **Today an in-memory node cannot report its block:** the take writes the low bound
   to `hooks.lease_base` and the high bound to a local, and only the authority reaches the superblock view
   (`engine.cpp:791-795`, `:546`, `:564-566`), so admin `STATUS` (`snc_server.cpp:1331`, `:1389-1392`) prints 0-0
   (FACT-SRC, Codex revision 2 item 1; revision 2 wrongly said it reports the block). The build publishes both bounds
   of an in-memory block (part of RF-4). Until then, and whenever an expected holder reports nothing or 0-0, the
   refound is **refused** unless independent covering evidence exists (a surviving witness state whose `next` is at or
   above every block it could hold). Witnesses are already stopped (step 1), so no node can take a new block between
   this capture and step 6. A node in the middle of a start or promotion either wrote its block to its superblock before minting
   (read in step 3) or minted nothing from it; once stopped it can write nothing more (Codex item 3, grants in flight).
3. Read, from stopped state only:
   - `snc_ctl high-water` of every directory of every space this authority serves (primaries, standbys, directories
     that never took a block), with both authority records; every one must name only `L` or nothing (0 or no file),
     else stop: a directory naming another ID is not this lineage's;
   - `snc_ctl witness-state` of every witness state file that still exists, restored or not, including any newer copy
     kept aside;
   - the in-memory blocks of step 2.
   `F` = the maximum of all of these and 2^32: `lease_hi` for in-memory blocks, and for state files the `next` of the
   chosen **and** of the accepted leases value. An accepted value whose COMMIT this copy never learned may have been
   chosen by the others and served as a block (Duet E-1). `V` = one more than the highest leases chosen version,
   accepted version and open instance in any state file read: a member left unreplaced with an accepted `OLD` value
   at `V` or above would otherwise be adopted in phase 1 of a later instance (found while folding in E-1).
4. Choose one restored copy. Run `snc_ctl refound-state` on it with a fresh random `NEW` (the tool can generate one)
   and the `F`, `V` of step 3. Record `B`, `L`, `NEW`, `F`, `V` and the output's hash.
5. Install that one output on every witness, replacing whatever each holds. Check that every installed file has the
   recorded hash (Duet D-2: one `F` everywhere by construction).
6. Start the witnesses normally. Ask each one on its own for `LEASES ID`; every one must answer `NEW`.
7. Restart each directory once with `--rebind-authority OLD:NEW@F --lease-authority NEW`, both members of a pair
   together. New directories and new spaces use `NEW` directly. In-memory nodes restart as new spaces (R4).

## 5. What it closes, case by case (against `AFR_WITNESS_RESTORE.md` section 1; INF until built and run)

All rows assume the precondition of 4.4 and a witness set that serves leases only, or accept R3 for the rest.

| Case | Today | With refound declared |
|---|---|---|
| A1, A3, A5 (restored majority answers) | reissues under the same ID | every member holds the rewritten file; the only chosen leases value is `NEW` at `max(N, F)` |
| A member not replaced in step 5 | (n/a) | if its file was read in step 3, it holds a version below `V`, learns `NEW` from the others and never teaches its older value (`paxos.h:232`). A file never read could be ahead of `V` and teach `OLD` back: step 3's "every state file that still exists" is load-bearing (T2) |
| N1 primary restarts | refused | refused (identity) until rebind; rebind passes (its high-water is in `F`); blocks `>= F` |
| N2 async standby missed creates, promoted | **reissues 8/8** | refused (identity) until rebind; the old primary's directory was read in step 3, so `F` is above its blocks: no reissue. **R1** if it is gone and no newer witness state survives |
| N3 sync standby promoted | refused | refused until rebind; passes |
| N4a, N4b second space, same authority | **reissues 8/8** | its existing directory refuses (identity); a new space is a new lineage under `NEW`, issued `>= F`, disjoint from every lease counted in `F` |
| N5 in-memory static cluster group | block reissued | its live block is read (once the build publishes it; refused otherwise) and counted in `F`, then it is stopped and restarts as a new space, not a rebind; a durable static cluster names its authority (`engine.cpp:784`) and is refused until rebind |
| Rebound directory took a `NEW` block above `F`, crashed before readiness, restarted with the same flag | (n/a) | every record names `NEW`: the flag is a no-op, no floor check, it starts normally |
| `--control` cluster | (not run) | leases part as above; placement and HA roll back with the witnesses, **not covered** (R3) |
| Directory not read in step 3, comes back later | (n/a) | refused by identity; rebind refused for good if its high-water `> F` (reseed only); if `<= F` its leases are all `< F` and `NEW` issues only `>= F` |
| Restored copy older than the authority's first round | (n/a) | the tool refuses unless `B = 0` is declared, with `L` nonzero; the rewritten value starts at `max(N, F) >= 2^32` |
| A crash during a rebind | (n/a) | file and superblock may disagree; refused without the flag, finished with it |

## 6. Residual limits (stated, not closed)

- **R1, evidence missing from `F`.** Leases issued by `OLD` are not in `F` when their only evidence is missing,
  omitted or stale: a directory lost for good, or not read; a directory itself restored from an older backup, which
  understates what it used; moved-in objects deleted, checkpointed out and reclaimed (a primary's checkpoint does not
  raise `next_lease` to what it saw, `engine.cpp:1847`, standbys only); in-memory blocks from earlier runs; WAL segments deleted from a directory with no checkpoint (nothing on disk records how far its WAL went, so neither `snc_ctl high-water` nor recovery can tell). Those IDs
  may be issued again under `NEW`. R1 is empty when the newest witness state from before the loss survives and is
  read in step 3 (its `next` is above every block `OLD` issued); it bites when every newer copy is gone, which is the
  usual reason to restore. AD and etcd cover this kind of gap with a margin, Ceph does not. The tool can add a margin
  to `F`, but none is derived, so it stays a limit. UNRESOLVED. Accepted as a stated limit by RF-2 (2026-12-20), kept
  visible in the AFR-R-19 row and in `SNC_GUARANTEES.md` section 13.2.
- **R2, undeclared or late-declared restore.** Out of contract, as F-0 (section 3), and so is a refound after the
  restored witnesses served a leases request. The node refusals that exist today ("block below one this directory
  used", N1/N3) are the only production signal; the runbook treats one as an incident, not as a cue to refound and
  carry on. A live VM revert that keeps the witness processes running is undeclared by nature.
- **R3, the other machines on the same witnesses.** A pair takes its leases from its HA witnesses by default
  (`snc_server.cpp:827`), and those also hold `ha/<group>` (`snc_witness.cpp:148-152`); a `--control` set also holds
  placement. The restored file rolls those back: HA terms, degrade grants, slot ownership and committed moves. The
  refound tool leaves them as restored. They stay out of contract until AFR-D-13 (`PAXOS_BALLOTS.md` section 7).
- **R4, in-memory nodes.** Their live blocks are counted once the build publishes them (the refound is refused before
  that, or when one is missing, without covering evidence); blocks from earlier runs are not (R1), and their objects
  are gone when they stop. They come back as new spaces.
- **R5, rebind names the wrong `OLD`.** A directory of another lineage rebound into `NEW` merges two lineages when its
  leases are below `F`. Operator error, not detected.
- **R6, random ID collision.** `NEW` is 64 random bits, the same assumption every authority ID makes today.
- **Cost.** A full outage of every space on the authority from step 1 to step 7, like etcd's restore or an AD forest
  recovery. Every directory restarts once with the rebind; one with high-water above `F` can only be reseeded. Step 3
  scans every directory (the N2 scan measured 0.83 s for 400k records).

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

- Persistent formats: **none**. The rewritten state file uses the existing line types; the node rewrites existing
  fields only.
- Data wire, replication wire, Paxos wire: **none**. Witness code: **none**.
- Command-line: one `snc_server` flag; three `snc_ctl` commands (two read-only, one offline rewrite).
- Code: the offline rewrite, the high-water max-scan, the idempotent rebind at two node check sites, and publishing
  an in-memory node's block bounds in its superblock view (`STATUS` then reports them).

## 9. Owner decisions (cody), each separate

- **RF-1** Make a declared restore of a lease authority's state a **supported** history for ObjectID uniqueness through
  refound (section 4.4): offline, with every node stopped, declared before any leases request is served. Undeclared or
  late restore stays out of contract (R2); the HA and placement machines on the same witnesses stay out of contract
  until AFR-D-13 (R3). Recommendation: **yes**.
- **RF-2** Accept R1 as a stated limit: IDs whose only evidence is missing, omitted or stale are outside the supported
  history, with no margin claimed. Recommendation: **yes**, with the AFR-R-19 row saying so. Alternative: a fixed
  margin on `F`, recorded as judgement, not proof.
- **RF-3** K3 (every witness start is a recovering start, halting on a simultaneous majority restart). Recommendation:
  **no for now**; decide it with AFR-D-13.
- **RF-4** Build authorization for section 4 (offline rewrite, high-water scan, rebind) and the tests in section 10.
  Recommendation: after Codex and Duet clear this revision; needs cody's explicit yes.

## 10. Tests the build would have to pass (proposed)

`experiments/afr_witness_restore/restore_reissue.py` grows a refound mode; every case must refuse or issue `>= F`:

- T1 A1, A3, A5 through the procedure: every member answers `NEW`; zero blocks under `OLD`; every block `>= F`.
- T2 One member's file not replaced: it learns `NEW`; no value with `OLD` is chosen afterwards.
- T3 N2 with the old primary's directory read: zero reissued; with it deliberately left out and no newer witness
  state: reissue reproduced (R1).
- T4 N4a, N4b, N5: refused before rebind; after rebind blocks `>= F`; a new space's IDs disjoint from every lease `< F`.
- T5 A directory with high-water `> F`: rebind refused; `<= F`: accepted; a mutant without the floor check is caught;
  a mutant that takes a record's lease without + 1 is caught.
- T6 Codex's lost-COMMIT schedule after the refound (A and B accept X at `v`, COMMIT reaches only A, A goes offline, B
  restarts): the result is X or a refusal, never a second value at `v` (Paxos as today: no reset at start).
- T7 A majority of witnesses restarted after `NEW` was chosen and a block taken (Duet's T12): no second ID, no block
  below that block's end.
- T8 The tool refuses: chosen ID not `B`; `B` neither `L` nor 0; `NEW` equal to `L`; `F < 2^32`; `V` not above the file's version; no room for one take.
- T9 Restored copy with an empty and with a pre-identity leases body: refused unless `B = 0` with `L` nonzero; then `next >= F`.
- T10 Copy holding an accepted but unchosen `OLD` value at the next instance: cleared by the rewrite; the first take
  issues `>= F`.
- T11 Crash between the rebind's file write and superblock write: refused without the flag, completed with it.
- T12 Rebound directory takes a `NEW` block ending above `F`, crashes before readiness, restarts with the same flag:
  starts (no floor refusal). A directory with any `L` record and high-water above `F`: still refused.
- T13 A real in-memory node's admin `STATUS` reports exactly its granted block, with no newer witness copy; and the
  refound refuses when an expected holder reports 0-0.
- T16 A real fresh standby: handshake, stop before any restart, assert raw records (superblock 0, file `L`); rebind
  passes the floor and starts; crash right after the file rename leaves (0, `NEW`), which starts with and without the
  flag; (0, missing) is refused by the flag and otherwise behaves as today.
- T15 A copy holding an accepted, uncommitted leases value with a higher `next` than its chosen one: `F` and `V` cover
  it; an unreplaced member holding it does not get it adopted.
- T14 Backup with an empty leases body (`--from 0`) and directories recording `L`: rebind uses `L`; a directory
  recording another ID is refused.

## 11. Review

**Revision 0**, two Opus reviewers told to break it (one on the witness protocol, one on the node side); both broke it:
- Protocol: an empty or pre-identity restored base got a fresh ID at its own `N` with no floor; a member left on a
  newer copy taught the others its OLD value through PREPARE bases, COMMIT and `read_latest`; an accepted but
  unchosen OLD value stalled the procedure; witnesses could run with different `F`; in-memory nodes; a refound after
  the witnesses served; R3 covers plain pairs; line references.
- Node side: the late-refound break; high-water off by one (records count as lease + 1); in-memory nodes; pair
  handshakes compare configured IDs; the "later restore refused" claim was wrong; `--control` not covered; R1 width;
  slot moves are not a rebind site.
- Could not break (both): racing proposers; LATE replies; re-minting inside a directory's own lease after a restart;
  a directory restored from its own backup after the rebind; seeds from rebound or unrebound primaries; a promotion
  racing the rebind; counter-mode leases; a directory above `F`.

**Revision 1** (`6b0320f`): Codex **HOLD** (PR comment 7879203226), Duet **FINDINGS** (`REVIEW_PR481_6b0320f7.md`, Duet
`7f494c9`). Each finding was checked against the code before applying:
- Codex 1 / Duet D-1, the promise reset at every flagged start forgets a valid accepted value: CONFIRMED (revision 1
  said "drops ... at start" and kept the flags until a later restart). Fixed by removing every runtime witness change:
  the reset happens once, offline, in the rewritten file (4.1).
- Codex 1, `control::lease_authority_id` returns the first success: CONFIRMED (`tools/control.h:172-181`). Step 6 asks
  each member on its own.
- Codex 2, `next >= F` alone misses a TAKE starting at `F - 1` from a pre-identity base: CONFIRMED (the acceptor sees
  only the new `next`). Fixed: after the rewrite, every base has ID `NEW` and `next >= F`, so no such base exists;
  the pinned `NEW` is in the file, and no other generation can be chosen. The learn-path list (load, READ, local
  fallback, PREPARE, PROMISE adoption, ACCEPT, COMMIT, local learn) needs no filter, because Paxos runs unchanged from
  the rewritten state; T9 of revision 1 (expecting OLD to be learned despite the filter) is replaced by T2.
- Codex 3, grants in flight, consistent scans, volatile counters vs stopping nodes, stale-restored evidence, `F >=
  2^32` and exhaustion: CONFIRMED as gaps in the wording. Fixed: every node stopped before the inventory (in-memory
  live blocks read first), scans of stopped directories only, R1 lists missing, omitted and stale evidence, the tool
  enforces `F >= 2^32` and room for one take.
- Codex, crash-safe rebind between the file and superblock writes: CONFIRMED (two separate writes). Fixed: ordered,
  idempotent, the mix accepted only with the flag (4.2).
- Duet D-2, one `F` everywhere: fixed by construction (one rewritten file, hash checked). D-3, when the scan runs:
  only in `snc_ctl` and on a rebind start. Duet's missed-directory cost (reseed only) is in Cost.
- New since revision 1 (not asked by either reviewer): the newest pre-loss witness state, if it survives, puts every
  `OLD` block below `F`; R1 is empty then.

**Revision 2** (`59e95bf`): Codex **HOLD** (PR comment 7879876217): keep the offline rewrite; two gaps. Both checked:
- In-memory live blocks are not reported (STATUS prints 0-0): CONFIRMED at `engine.cpp:791-795`, `:546`, `:564-566`.
  Fixed: the build publishes both bounds; the refound is refused for any expected holder that reports nothing, unless
  covering witness evidence exists; N5 restarts as a new space (4.4 step 2, T13).
- A retried rebind after the first `NEW` block hits the permanent floor refusal: CONFIRMED (revision 2 ran the floor
  check on every flagged start). Fixed: all-`NEW` records make the flag a no-op; the floor check runs only while a
  record names `OLD`, which is before any `NEW` take (4.2, T12).
- T9 clarification: the backup's ID (0 for an empty backup) and the former lineage the directories record are
  separate inputs; the rebind uses the lineage (4.1, 4.2, T14).

Duet **APPROVE** at `59e95bf` (design only, Duet `3a03f21`) with E-1: `F` must also take the `next` of a copy's
accepted leases value, which may have been chosen elsewhere with its COMMIT lost. CONFIRMED and folded in (revision
3a, step 3). Folding it in found a sibling: `V` must also exceed every accepted version and open instance, or an
unreplaced member's accepted `OLD` value could be adopted in a later phase 1.

**Revision 3a** (`84a609a`): Codex **HOLD** (PR comment 7879917689) on one rebind case: a normally verified standby
holds (superblock 0, file `L`), which revision 3a refused as "another ID". CONFIRMED at `engine.cpp:1112`,
`:1134-1137`, `:1146-1149`, `replication.cpp:794-798`. Fixed: 0 and a missing file are absent evidence, distinct from
a foreign nonzero ID; (0, `L`) rebinds, (0, `NEW`) is already rebound, (0, missing) is never verified by the flag
(4.2, T16). Editorial: `B = 0` with `L` nonzero in section 5 and T9, the `L`-or-absent check in step 3, `NEW != L`
in 4.1.

Codex and Duet review revision 3b next.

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
