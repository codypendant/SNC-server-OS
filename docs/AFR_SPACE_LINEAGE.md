# One lease lineage per space: detecting and refusing a second authority (design)

Status: **PROPOSED, revision 5**, docs only until the build go of 2026-12-18 (`docs/handoff/AD_Owner_Decision.md`); Codex APPROVED it FOR DOCUMENTATION MERGE at `7cef58f`
(2026-12-14 18:54 UTC, `docs/handoff/PR284_Codex_Final_Review.md`) as research and proposed design. The premise is
ACCEPTED as contract direction (cody, 2026-12-14 05:29 UTC, `docs/handoff/SPACE_LINEAGE_Owner_Decision.md`). **Owner
decision 2026-12-14 20:05 UTC (`docs/handoff/SPACE_LINEAGE_D1_D8_Owner_Decision.md`): D1-D7 ACCEPTED as design
directions, D8 REJECTED for now; nothing frozen or authorized to build.** AFR-R-45 must be fixed before N3 (D7) is
implemented, and the cluster-admission prerequisite (section 7) stays open. N1, N2, N3, N4 and N4b are implemented (cluster admission slices 3 to 6, section 13); SL-5 is closed as
a design finding and implementation conformance is unverified. No engine, witness, wire-protocol or persistent-format implementation is authorized. **RL-B stays
UNRESOLVED** and **AFR-G-01 stays PARTIAL**. The witness rollback limits and the F9 requirements
(`docs/PAXOS_BALLOTS.md` 6, 9) are unchanged.

Revision 2 answers an adversarial review of revision 1 (three reviewers, told to break it; section 12). Two of them
broke revision 1 independently, one with a run on the current engine: a standby's directory, never verified,
restarted as a standalone primary with no lease source, then given a second authority, reissued 8 of 8 IDs of the
space's first lineage. Revision 2 adds rule N3 for it and N4 for slot moves, corrects N2 (as worded it refused the
ordinary promotion), narrows the claims, and lists the residuals it cannot close.

Revision 3 answers Codex's HOLD on revision 2 (`docs/handoff/PR284_Codex_Review.md`). SL-1: N3 also refuses an
ordinary standalone primary whose role file is lost, which restarts today; section 4 (N3) now covers that case, with a
run of today's behaviour and the proposed refusal, and finds that nothing durable on disk tells such a directory from a
former standby's. N3 stays fail-closed, and the new standalone limitation is a decision of its own (D7). SL-2: each
decision in section 10 stands alone, and accepting this document authorizes none of them; N1-N4 do not enforce
AFR-G-01 across authority quorums that never communicate, and section 10 states which decisions depend on which.
SL-3: a second adversarial pass on revision 3 by two reviewers of another model (section 12.2); its findings are
applied, including a break of the D8 idea.

Revision 4 answers Codex's final re-review of revision 3 (SL-4, cody's relay 2026-12-14 16:20 UTC): revision 3's N4
gate (a control-plane placement source must be present) is a caller-supplied callback and proves nothing about
lineage. A run on today's engine confirms it: two Engines on different authorities, both with placement callbacks,
move a slot through the Engine API and the destination then aborts on "ObjectID minted twice". N4 is replaced by an
explicit comparison of the two sides' recorded authorities, refused before anything is written (section 4, N4;
section 12.3).

Revision 5 answers Codex's re-review of revision 4 (SL-5, cody's relay 2026-12-14 18:11 UTC): a matching current
authority says nothing about IDs a directory minted from its own counter before it adopted that authority (N2). Run on
today's engine, Codex's six steps: two standalone spaces with different UUIDs mint the same IDs, both adopt one
authority, a slot moves through the Engine API; revision 4's N4 admits it, and the ID the destination had acknowledged
for its own object (or had issued and deleted) then names the source's object. N4 gains a second rule: **only IDs
minted from lease blocks move** (section 4, N4, rule N4b; section 12.4).

Labels follow `docs/ENGINEERING_PRINCIPLES.md`: FACT-SRC (read in this repository; `src/` and `tools/` as on main
`fc2a6f4`), FACT-RUN (run here), FACT-EXT (read in another project's primary source), INF (inferred), HYP (not checked).
Sections 1-12 describe the proposal as written; section 13 records what is built (N1 to N4b).

## 0. Summary

| Item | Answer |
|---|---|
| The problem | Two lease authorities whose counters overlap hand out the same blocks (both start at 2^32). If nodes of **one space** mint from both, an ObjectID of that space names two objects. RL-B: 8 of 8 [FACT-RUN, `docs/AFR_ROLE_LOSS_RECOVERY.md` 5; rerun on `fc2a6f4` with R-RL-2 merged: same space 8 of 8, different space 8 of 8, control refused, `experiments/afr_role_loss/output_fc2a6f4.txt`] |
| Where it enters | Where a directory of a space binds to an authority without comparing it with one the space already has: a space created a second time from a supplied UUID (E2, E6); a standby's directory that becomes a primary without a verified authority (E3b, found in review); adoption by a directory that already holds another authority's blocks (E10); a slot import between spaces of different authorities (E15, Engine API only). Every other path already compares authorities (section 3) |
| Design | Four refusals, no client, replication or node-link wire, witness-state or on-disk format change. **N1** a space UUID is created once, by the generator or by `snc_ctl init`; a directory that can mint never takes a supplied UUID at creation. **N2** a directory with no authority on record takes its first one from its own block only if it was created as a primary and never held a block. **N3** a directory that may hold a standby's records never starts as a primary without a verified authority, with or without lease blocks. **N4** objects move only between nodes that record the same authority, each side comparing before it writes anything (one field added to two internal admin move verbs; no data wire change) |
| What it costs | A standalone primary (no lease source) whose role file is lost or damaged restarts today through the start barrier; under N3 it is refused and has no supported way back (section 4, N3; D7). Nothing durable tells its directory from a former standby's, so no exception is proposed. The pair bootstrap order changes (N1, section 8) |
| What it cannot do | Detect two authorities that never communicate and share a space UUID; a copied or rolled-back authority state (F9); copied directories; operator misstatements through `--adopt-role primary`; duplicates created before N1. Detecting them needs coordination or a shared registry, which SNC does not have and this design does not add (sections 6, 7) |
| Decisions for cody | Eight, section 10, each separate, one recommendation each. Accepting this document decides none of them |

## 1. The premise and what it covers

The premise (ACCEPTED): **one SNC space UUID belongs to exactly one authoritative lease-allocation lineage.** A lineage
is one lease authority (its permanent ID, `docs/AFR_LEASE_REUSE.md` 7.7) together with its monotonic counter history.
One lineage may serve many spaces (every group of a `--control` cluster; several pairs on one lone `--leases`
authority); one space has exactly one lineage. A space served by two lineages is a **violation** of AFR-G-01, not a
case outside it.

What the premise does and does not cover [INF, from `AFR_LEASE_REUSE.md` 7.4 A1-A4]: mints from **different blocks of
one lineage** never collide, because the lineage's blocks are disjoint (A1). So a collision between blocks inside one
space needs two lineages, which the premise forbids. Other ways to reuse an ID stay separate and open: reuse inside
one held block after a lost superblock write (AFR-G-02, AFR-R-34), copies of a directory (E0), and a rolled-back
authority (F9). AFR-G-01's wording is unchanged.

## 2. Prior art: "same identity, independent bootstrap"

| System | How the identity is made | What is checked | Two independent bootstraps with one identity | Source |
|---|---|---|---|---|
| etcd | at bootstrap each initial member's ID is the first 8 bytes of SHA-1 over its sorted peer URLs and the cluster token (no time for initial members: `NewMember(..., nil)`); the cluster ID is the first 8 bytes of SHA-1 over the member IDs | a peer rejects a request whose cluster ID differs ("request cluster ID mismatch", `server/etcdserver/api/rafthttp/http.go`) | two clusters bootstrapped from the same configuration and token get the **same** cluster ID. The guide's answer is an operator rule: "If spinning up multiple clusters (or creating and destroying a single cluster) with same configuration for testing purpose, it is highly recommended that each cluster is given a unique `initial-cluster-token`." The token is chosen by the operator, so it helps only if operators choose distinct ones | FACT-EXT: `etcd-io/etcd` tag `v3.5.17`, `server/etcdserver/api/membership/cluster.go` (`NewClusterFromURLsMap`, `genID`), `member.go` (`computeMemberId`); [clustering guide v3.5](https://etcd.io/docs/v3.5/op-guide/clustering/) |
| Kafka KRaft | before KIP-1262 the operator formats each directory with a cluster ID (`kafka-storage format --cluster-id`), a supplied value. KIP-1262 (Accepted): "the initial KRaft leader ... will randomly generate a cluster id as part of the bootstrap metadata write"; `meta.properties` v2 may lack it and learns it later | "If this ID doesn't match the KRaft leader's ID, the leader will reject requests from the node"; only when both sides have one | not detected. A rejected alternative in the KIP lists as its con that a deleted or changed `meta.properties` lets a node join another cluster | FACT-EXT: [KIP-1262](https://cwiki.apache.org/confluence/display/KAFKA/KIP-1262:+Enable+auto-formatting+directories) |
| TiKV / PD | "When a new PD cluster is deployed, PD generates random cluster IDs"; "TiKV gets the cluster ID from PD and stores the cluster ID locally when it is initialized" | at each start TiKV compares its stored ID with PD's; on a mismatch "TiKV exits". The common cause: a new PD cluster with old TiKV data | not detected between PD clusters that never meet [INF] | FACT-EXT: [TiDB cluster management FAQ](https://docs.pingcap.com/tidb/dev/manage-cluster-faq) |
| CockroachDB | `cockroach init`: "one-time initialization of a new multi-node cluster" | a node whose stored cluster ID differs is refused (CockroachDB troubleshooting, as cited in `AFR_LEASE_REUSE.md` 7.7) | the one-time init is the guard; nothing compares two clusters [INF] | FACT-EXT: [cockroach init](https://docs.cockroachlabs.com/docs/v24.3/cockroach-init) |
| Ceph | the operator runs `uuidgen` and writes the `fsid` into `ceph.conf`; "The `fsid` is a unique identifier for the cluster"; the monitor map is created with it (`monmaptool --fsid`) | not read here (HYP) | uniqueness rests on the operator's generator | FACT-EXT: [Ceph manual deployment](https://docs.ceph.com/en/reef/install/manual-deployment) |
| ZooKeeper | no cluster identity; zxids carry the leader's epoch | the epoch orders leaders inside one ensemble | not addressed | as cited in `AFR_LEASE_REUSE.md` 7.2 (second-hand here) |

What SNC takes [INF]:

1. **Create the identity at one explicit bootstrap.** Prior art often lets the operator supply it (Kafka's
   `--cluster-id` before KIP-1262, Ceph's pasted `fsid`); KIP-1262 moves Kafka to generation by its leader, and etcd
   shows what supplied or derived identities cost: identical configurations give identical identities. SNC chooses
   generation only (N1).
2. **Store it on every member and check it at every contact.** SNC already does this for the authority ID (7.7-7.9) and
   the space UUID (superblock, `Hello`, seed).
3. **None of these systems detects two independent bootstraps with one identity before they talk.** Detection happens
   at first contact (a peer refuses the other ID). SNC's handshake and seed do the same.

Not taken: a cross-deployment registry (none of these systems runs one, and SNC has none); identities derived from
configuration (etcd's failure mode).

## 3. Every entry path (point 2)

How a directory gets its space UUID and binds to an authority today [FACT-SRC], and the proposal. "Record" means the
superblock's `lease_authority`; "verified" means `DIR/lease_authority` (7.9).

| # | Path | Space UUID from | Authority bound by | Today: second lineage for the space? | Proposed |
|---|---|---|---|---|---|
| E1 | new directory, primary, no UUID given | `random_uuid()` (`getrandom`, 128 bits; `engine.cpp:1038-1039`, `storage.cpp:273`) | its first block, in the first superblock write (`engine.cpp:1200`) | no (collision about 2^-128 per pair) | unchanged |
| E2 | new directory, primary, `--space-uuid` or `Config::init_uuid` | the operator (`snc_server.cpp:664`; documented in `docs/REPLICATION.md` "start new on both sides" and `docs/CLUSTER.md` `--space-uuid U0`) | its first block | **yes**: the same UUID on another authority is a second lineage. RL-B's group B got the shared space this way (the harness's `kUuid`) | **N1: refused** |
| E3 | new directory, standby, `--space-uuid`, no seed | the operator | nothing until an accepted `Hello` writes the verified file (`replication.cpp:727`, `same_authority` `:695-701`); the record stays 0 until the next start reads the file (`engine.cpp:1053-1058`) | not while it stays a standby: a standby mints nothing (A3); its promotion needs the verified file (7.9) | unchanged (an assertion, checked by the handshake before anything is received) |
| E3b | E3's directory, or any standby's, restarted **without** `--standby` and with **no lease source** | its directory | none: it starts as a standalone counter primary, because the former-standby gate runs only with lease blocks (`engine.cpp:1112`: `... && cfg_.lease_blocks && ...`) and the replicated-node check (`:750-752`) does not apply to a standalone node; the barrier then writes role `primary`. A later start with any authority adopts it (E10) | **yes** [FACT-RUN, review A, engine-level: a standby of space U created naming B, never connected, restarted standalone (minted lease 1, role `primary`, record 0, `lease_hi` 0), then started with a fresh authority B: same space as P on A, **8 of 8 reissued**] | **N3: refused** |
| E4 | `--control`: the group's space from the placement map | `snc_ctl init` (`random_uuid()` per group, `tools/snc_ctl.cpp:194`), stored by the `placement` machine on the quorum that also runs `leases` (`tools/control.h:260`; `PLACEMENT INIT` chosen once) | the control quorum's blocks; the stored map's `cluster_id` must match | no, unless a map is copied into another quorum | unchanged; N1 keeps the map as the one supplied source |
| E5 | seed (`--seed-from`, reseed) | the source's superblock (`seed.cpp:291-298`) | `SNCSEED3`: both sides compare the authority ID; the source answers only with a verified authority (`seed.cpp:141-147`) | no | unchanged |
| E6 | `--rejoin` | the peer's seed if the peer serves as primary (E5); else the node's own directory | as E5, or its directory | only through E2: an **empty** directory with `--space-uuid` and no primary peer creates the space (`snc_server.cpp:925-970`) | N1 refuses that start (section 8 for the supervisor pattern) |
| E7 | promotion in place | its directory | a fresh block checked against the configured and recorded IDs (`take_lease_block`, `engine.cpp:2143-2160`); the verified file required (7.9) | no | unchanged |
| E8 | offline promotion (a standby's directory started as a primary) | its directory | as E7, after the start gate for role `standby`, malformed, or missing-and-tracked (`engine.cpp:1108-1115`) | no with lease blocks; E3b without | N3 extends the gate to every start |
| E9 | legacy adoption (`--adopt-role primary` on a directory from before role files) | its directory | its first block | not by itself (such directories hold no block IDs, 7.9); two **different** legacy directories of one space, each adopted as a primary on a different authority, give two lineages. That needs an operator misstatement (one of them is a standby's disk), accepted on the operator's word when no peer answers (`snc_server.cpp:982-990`) | residual, section 7 (operator statement) |
| E10 | adoption by a directory with no authority on record (written before 7.7; a standalone node given an authority; a superblock written back by an old binary) | its directory | the first authority whose block passes the below-used check (7.7) | **yes** when the directory already took blocks from another authority; and through E3b | **N2** |
| E11 | restored or copied directory (a copy of a stopped primary's directory as a standby is documented, `docs/REPLICATION.md`) | the copy | its record | no while the record is set: another authority is refused (7.7); with record 0 it is E10 | covered by the record, N2 and N3; copies stay a residual (section 7) |
| E12 | authority replaced (fresh witnesses) | — | a new ID | no for bound directories, which refuse it (7.7); a new directory created with the old UUID (E2) was the way round it | N1 closes that way round (section 5) |
| E13 | old binary | as E1/E2 | as today | E2, E3b remain on an old binary; an old binary writing a superblock back clears the record (7.7) | migration rule (section 8) |
| E14 | in-memory node | no directory | blocks when configured (`engine.cpp:735-740`) | cannot replicate or be promoted (7.8) | unchanged |
| E15 | slot import (objects keep their IDs, `docs/MIGRATION.md`) | the destination group's space | the destination's authority | not through `snc_server`: the mover exists only under `--control` (`snc_server.cpp:1383-1386`), where every group takes blocks from one quorum. **Through the Engine API, yes** [FACT-RUN, review A: two static groups each on its own authority, a slot moved A to B with `seal_slot`/`export_slot`/`stage_slot`/`update_placement`, then a create in B aborted: "ObjectID minted twice"; rerun with placement callbacks on both Engines, `experiments/afr_space_lineage/cross_lineage_move.cpp`: the same abort, 3 of 3] | **N4** (revision 4: each side compares the peer's recorded authority with its own) |

## 4. The design (points 1 and 3)

### N1. A space UUID is created once

A directory that can mint (anything started without `--standby`) takes its space UUID at creation from exactly one of:

- the generator (`random_uuid()`), for the first directory of a new space outside `--control`;
- the `--control` placement map: `snc_ctl init` generated it, and the `placement` machine on the quorum that hands out
  the blocks stores it.

Every other source is refused before anything is written: `--space-uuid` on a new primary directory (pair or static
`--cluster`), an Engine `init_uuid` that does not come from the map, `--rejoin` on an empty directory with no primary
peer, and `--space-uuid` together with `--control` (today the map silently overrides it, `tools/control.h:260`). The
Engine cannot tell where `init_uuid` came from, so the implementation needs a provenance field in `Engine::Config`
(set only by `control::apply`); this is not a format change. `--space-uuid` stays valid for a standby (E3), as an
assertion the handshake checks.

N1 alone does not keep a supplied UUID from founding a space: a standby created with `--space-uuid` and later started
as a primary without verification would found it. Only N3 closes that route, so N1's coverage assumes N3 (D7).

### N2. Adoption only by a founder

A directory has **no authority on record** when its superblock record is 0, it has no verified file, and no handshake
verified one in this run. Such a directory takes its first authority from its own block only if:

- its role reads `primary` and is tracked (it was created as a primary; under N3 a standby reaches that role only
  through a verified promotion, which leaves the verified file, so it does not reach this rule; **without N3 an E3b
  directory reaches role `primary` through the barrier, `engine.cpp:1506`, and passes this rule as a founder, so N2's
  safety assumes N3**, D7), or it is a legacy directory adopted with `--adopt-role primary` (E9: a legacy directory
  keeps its own path, accepted on the operator's word), and
- it never held a block itself (`lease_hi == 0`, its own `next_lease < 2^32`), and its WAL and checkpoint hold no ID at or
  above 2^32.

**Amended at implementation (slice 4, owner's yes by the merge tap):** the role condition is enforced by the
former-standby gate (L1-F), which refuses a role `standby`, malformed, or missing-and-tracked directory with no verified
authority before N2 runs; the legacy exception above is added so the text agrees with E9 and N3. A legacy directory
with block evidence is refused by the second condition. One more state passes the role gate: role `primary` with the
tracking bit clear, left by a legacy adoption that stopped between its barrier's role write and the tracking commit
(`engine.cpp`, after `finish_barrier`). That adoption already committed its first block and its authority record
(step 7, before the barrier), so it has an authority on record and N2 does not apply; with record 0 it would need a
lost superblock write as well, and then its block evidence (`next_lease`, IDs) refuses it. A counter-mode legacy
adoption in that state raised `next_lease`, so AD-1 refuses its later adoption.

The second condition is evaluated **before** the first block is taken or anything is written: a scan of the
checkpoint and of every WAL record still present, from the oldest segment's first LSN, so a prefix reclaimed by a
checkpoint is skipped and records the checkpoint covers but a kept segment still holds (a deleted ID) count (built
this way); or the adoption recorded only after replay. Today the block is recorded before
replay (`engine.cpp:1200`, then the superblock commit; the post-replay ID check is at `:1381-1384`), so a refused first
start would leave the new authority recorded and the next start would pass (review C).

IDs a standby received are not the directory's own mints; a promoted or verified standby has the verified file and is
outside N2. Revision 1 counted received IDs, and so refused the ordinary promotion: a standby's checkpoint raises its
`next_lease` above every replicated ID (`engine.cpp:1715`).

Anything else with no authority on record is refused and must be reseeded from a verified peer: a directory that
took blocks (written before 7.7, or written back by an old binary), and a directory whose first adoption write was
lost (record 0 again, its own IDs from blocks in the WAL). The last one is inside the fault model (one lost
superblock write); for a lone node it has no peer to reseed from (section 8, D2).

### N3. A possible standby's directory never starts as a primary unverified

The start gate for a directory that may hold a standby's records (role `standby`, malformed, or missing and tracked)
applies with or without lease blocks: without a verified authority the start as a primary is refused, whether the
node is configured with an authority or standalone. Before slice 5 the gate needed `cfg_.lease_blocks` (`engine.cpp:1112` at the time).
A legacy directory keeps its own path (`--adopt-role`, E9).

Cost, part 1 [INF]: a standby's directory can no longer be turned into a standalone primary without first meeting its
primary. Since L1-E a standby cannot start without an authority at all (`engine.cpp:750-752`), so only directories that
were standbys under an authority and are then started without one are affected, and of those only the ones today's
checks let through: a former standby whose `next_lease` is at or above 2^32 (`:1194-1196`) or that holds an ID minted
from a block (`:1381-1384`) is already refused standalone, outside the barrier gate. What N3 adds for former standbys
is the refusal of directories that hold no objects or only IDs minted before their lineage's first block, which is
E3b's shape: an identity hazard (a second founder of the space), not a data hazard. The full cost falls on standalone
founders (part 2).

Cost, part 2 (Codex SL-1): **an ordinary standalone primary whose role file is lost or damaged.** Before N3 (slice 5) its start went
through the start barrier (`engine.cpp:1108-1109`: role missing and tracked, or malformed), the gate at `:1112` does
not apply without lease blocks, no placement is asked without a control plane, and the barrier writes role `primary`
again. Under N3 the same start needs a verified authority, which a node with no lease source can never obtain, so the
directory never starts again, though its superblock, WAL and checkpoint are intact. [FACT-RUN for today's outcomes,
`experiments/afr_space_lineage/standalone_role_loss.cpp`, `output_fc2a6f4.txt`, unchanged engine; N3's outcome is the
proposed gate's predicate evaluated on the directory, not a run of a changed engine: a standalone primary with 8 objects, role file removed, and again with it damaged: today **started**
both times (role `primary` rewritten); N3 **refused** both. The E3b directory: today started, N3 refused.]

Can anything durable tell the two apart? The question is whether a directory whose role file is gone (or damaged), with
no verified authority, was never a standby. What the engine reads at that point [FACT-SRC, FACT-RUN, the run's
provenance section]:

| Evidence | Standalone primary, role lost | Verified standby, role and verified file lost | Never-connected standby, role lost | Provenance? |
|---|---|---|---|---|
| role file | missing | missing | missing | the fault itself |
| `kSbRoleTracked` | set | set | set | no: both roles set it (`engine.cpp:1142`) |
| superblock record | 0 | 0 | 0 | no: a standby's record is 0 until a later start reads the verified file (`:1053-1058`) |
| `lease_hi` | 0 | 0 | 0 | no: only a block sets it |
| `DIR/lease_authority` | absent | absent (lost) | absent | positive evidence only; its absence proves nothing, and it is a separate file lost by the same faults as the role file |
| `DIR/history` | present | present | absent | no: a connected standby adopts its primary's history (`:1346-1356`), a seeded one is given it (`seed.cpp:286`); a separate file |
| `next_lease` | 3 (grows on every primary start) | 1 | 1 | no (below) |
| WAL and checkpoint contents | its own records | its primary's records | none | no: replicated records carry no "received" mark, and the standalone check after replay (`:1381-1384`) refuses only IDs from blocks |

`next_lease` differs in the run, because a primary's start reserves leases and a standby's does not (`:1206`). It is
not provenance. It is a mint position that other histories also move: a standby's checkpoint raises it to its primary's
(`:1715`), a seed copies the primary's (`seed.cpp:293`), and a directory's first start as a standalone primary, which
is exactly E3b's step, raises it too, so the second start of an E3b directory would already look like a founder's.
Using it would be the kind of rule SL-1 item 5 excludes: one that lets a former standby through on a coincidence of
counters. The same holds for the history file and for "holds data".

**Finding [INF from the table; nothing found to the contrary]: with today's on-disk format no durable state tells a
never-replicated standalone primary's directory from a former standby's once the role file is lost.** Every
distinguishing fact is either a separate file that the same faults remove, or a counter that other histories move.
The strongest candidate the second review tried, "holds data, every ID below 2^32, no record", is also defeated by a
history: a standalone founder adopts an authority (P6) and creates nothing afterwards; a standby catches it up by
handshake (not by seed, which would copy a `next_lease` at or above 2^32, `seed.cpp:293`) and then loses its role and
verified files; it holds only the founder's pre-adoption IDs, with `next_lease` 1 and record 0 [INF from FACT-SRC,
not run]. So N3 stays fail-closed and makes no exception, and the standalone limitation is put to cody as its own decision
(D7). An operator who writes the role file back by hand makes exactly the unverified assertion N3 exists to refuse;
that stays unsupported (section 7, crafted state).

What would give real provenance, recorded for a later decision (D8), not proposed for now: a superblock flag
"founded as a primary, never a standby", set in the first superblock of a directory created as a primary (not by a
seed, which writes a fresh superblock without it, `seed.cpp:292-298`), cleared in the superblock that every start
as a standby commits before any replica record can arrive (`engine.cpp:1208` precedes the workers and replication),
and never set again. N3 would then let a directory whose role is missing or damaged and whose superblock has the
flag start as a primary after role loss (an intact role `standby` stays refused whatever the flag says: a crash
between `write_role` at `:1012` and the commit at `:1208` leaves exactly that), and N2 could require the flag for
adoption. Limits: it is a persistent-format change (a new bit in the existing `flags` field, no layout change);
directories created before it never have it and keep the D7 limitation; an old binary keeps unknown flag bits when it
writes a superblock back (`wal_format.h:19`), so an old binary run as a standby keeps the flag, and so does an
unstarted copy of a founder's directory. **It does not survive one lost superblock write** (second review, BREAK
[FACT-SRC]): the superblock has two alternating copies and the valid one with the higher generation wins
(`storage.cpp:292-325`); if the standby start's commit is lost, the earlier generation with the flag is read back
after records have arrived, and a later role loss makes the directory look like a founder's. A lost superblock write
is inside the fault model (AFR-G-02), so with that combined fault (lost write, then role loss) the flag lets a former
standby through. It is therefore not full provenance either; making it so needs the flag cleared by a write whose
loss stops the standby from receiving (not designed).

### N4. Objects move only within one lineage

Rule: a slot moves only between two nodes that record the **same lease authority**, and each side checks that itself
before it writes anything for the move.

- **The lineage each side compares** is its own: the authority ID recorded in its superblock (7.7), which every block
  it took was checked against (`take_lease_block`, `engine.cpp:2143-2160`: the block's ID must equal the configured ID
  and the record). It is durable and verified by the authority's own answers, not supplied by a caller (an in-memory Engine has
  no superblock and today discards the ID `take_lease_block` returns, `engine.cpp:732-737`, so its record stays 0; the
  implementation keeps that ID as its in-memory lineage, or in-memory Engines take part in no move). A node with no
  recorded authority (0) takes part in no move: every move call is refused.
- **What carries the peer's lineage:** every move answer reports the answering node's recorded authority (`HAVE`,
  `ROLE`, `INFO`, export and stage answers, and the `SlotReport`), so the driver has the destination's before any
  seal, also for an empty slot where no stage precedes the seal (`tools/migrate.h:832-868`); every request that changes state for a move carries the peer's (`seal_slot` the
  destination's, `stage_slot` the source's). The receiving Engine compares it with its own record as the first step of
  the call, before the seal record, before `stage_admit` and before any object is written or any placement adopted for
  the move, and refuses on a difference with a status that writes nothing. The comparison reads the published copy of
  the record (`publish_sb_`), not `sb_`, which a promotion changes on another thread (`:1584-1590`). In the driver's
  order (copy ahead, seal, final copy, stage, commit) the first call that would write, a copy-ahead stage or, for an
  empty slot, the seal, is refused, so a cross-lineage move stops before any object is staged and before the source is
  sealed.
- **The driver stops, not loops:** it compares the two groups' reported authorities before it records `PREPARED`, and
  refuses the move there; a node's lineage refusal has its own status, which the driver treats as abort, not retry
  (today every non-OK stage or seal in `PREPARED` is retried, `tools/migrate.h:852,864`).
- **What it costs:** two Engine calls gain one argument and the answers one field; in `snc_server`, the admin move
  verbs `MOVE SEAL`, `MOVE STAGE` gain the peer's authority and `MOVE EXPORT`/`STAGE` answers report it
  (`tools/migrate.h:220-259`; the driver forwards what each side reported). That is a change to the internal admin
  move verbs between `snc_ctl` and nodes: no new verb, no new coordinator, and no change to the client, replication,
  seed or node-link wire, witness state or on-disk format. An old driver's requests are refused as malformed (fail
  closed). It is needed because the Engine API has no other channel through which the destination can learn the
  source's lineage; a callback's presence (revision 3) shows nothing.
- **Legitimate moves are unchanged:** all nodes of one `--control` cluster take blocks from their one control quorum
  (`tools/control.h:261-263`; the configured `--lease-authority` must match, L1-C/L1-D), so they record the same
  authority and every comparison passes [FACT-RUN for the Engine API below; for `snc_server` INF, P5].
- **What it does not cover:** a caller that forwards a forged peer ID is a crafted request (section 7); two quorums
  with one authority ID (a copied or rolled-back authority, F9) pass the comparison, as they pass 7.7's checks. The
  peer's authority reaches each side through the driver over the admin port, which has no authentication today
  (AFR-F-02, AFR-G-40): anyone who can reach that port can assert a matching value, as they can already send `MOVE STAGE`
  with objects of their choosing. N4 is therefore an identity binding in the sense of AFR-G-64: it stops
  misconfiguration, not an attacker; against a hostile admin caller it depends on admin-port authentication, which is
  left to the security spec (Duet, 2026-12-14, recorded after the merge; section 7). IDs a
  directory minted from its own counter before it adopted the authority are covered by rule N4b below, not by the
  comparison.
- **Why the record cannot change under a move [FACT-SRC, second review of revision 4]:** every primary records its
  authority at start (`engine.cpp:1200`) or promotion (`:1585`, committed before serving); a nonzero record never
  changes (`:1054`, `:2153`); a promoted destination standby carries the handshake-verified record, equal to its
  primary's (`seed.cpp:144-146`). A restart or failover in the middle of a move sees the same lineage.

Evidence [FACT-RUN, `experiments/afr_space_lineage/cross_lineage_move.cpp`, `output_fc2a6f4.txt`, unchanged engine;
the gates are evaluated as predicates on each Engine's callbacks and on the authority recorded in its superblock on
disk after its first start, the move itself runs on
today's engine, which has neither gate; 3 of 3 runs alike]:

| Case | Revision 3 gate (placement callback present) | Revision 4 gate (same recorded authority) | The move on today's engine |
|---|---|---|---|
| two groups on authorities `a1` and `b2` (both counters from 2^32), placement callbacks on both | allows | **refuses** (`a1` vs `b2`) | moved; the destination's next mint into the slot aborted: "ObjectID minted twice" |
| both groups on `a1` (the legitimate move) | allows | allows | moved; 64 new IDs in the slot, all distinct |

`snc_server` today [FACT-SRC]: each node checks a seal or stage against the move in progress in the placement of its
own control quorum, read linearizably (`tools/migrate.h:282-291`), and the quorum that serves its placement is the one
that hands out its blocks (`tools/control.h:261-284`, one member list). A node of another cluster therefore stages
only if its own quorum happens to have a move in progress with the same ID, slot and step; the check compares neither
the groups nor the authority. That makes a cross-lineage move through `snc_server` unlikely, not impossible, which is
why revision 4 puts the comparison into the Engine and the admin verbs rather than relying on it.

**Rule N4b (revision 5, Codex SL-5): only IDs minted from lease blocks move.** A slot whose objects include any ID
with a lease below 2^32 (minted from a directory's own counter, before it held an authority) does not move: the source
refuses to export it and the destination refuses to stage it, each checking the ID of every entry of the request
(with or without payload, before the payload/no-payload split, `shard.cpp:4194-4230`) before it writes anything; the
driver aborts the move. A non-final export skips objects not yet durable (`shard.cpp:4064-4066`), so a counter-ID
object created during copy-ahead is first seen by the final export: the guarantee is a refusal before the seal's
final export and the final stage, not before every copy-ahead. Objects copied ahead by then are block-minted and stay
inert (staged, never activated). The source may instead check every live object of the slot, durable or not, at each
export, which gives the refusal before any copy-ahead. The comparison of authorities cannot cover these IDs, because a counter
history is not part of the lineage: two directories of different spaces mint the same counter IDs (both counters start
at 1), and adopting one authority later changes nothing about them.

Why the rule is sufficient for the moving IDs, for directories that took every block under their recorded authority
[INF, from `AFR_LEASE_REUSE.md` 7.4 A1, A2; it does not cover reuse inside one block after a lost superblock write,
AFR-G-02, which stays separate]: every ID that can collide
with a pre-adoption ID is itself a counter ID, below 2^32 (A2: a counter stays below the first block, `engine.cpp:1194-1196`
and `:1381-1384`; obligation below). An ID at or above 2^32 was minted from a block of the one lineage that N4's
comparison establishes (a record never changes, IDs reach a directory only by its own mints, replication within its
space, or earlier moves under the same rules), and that lineage's blocks are disjoint (A1). So an incoming block-minted
ID collides with no ID the destination holds or ever issued: not its counter IDs (below 2^32), not its own blocks'
(disjoint), not IDs that arrived by earlier moves (minted once, in another block of the lineage).

Exception (third review of revision 5, UNRESOLVED): a directory from before 7.7 that held blocks of one authority with
record 0 and was later started on another already adopted the second one today: `take_lease_block` accepts any
authority for record 0 and checks only the floor (`engine.cpp:2148-2154`), so it records the second authority while
holding the first one's IDs at or above 2^32. N2 refuses such an adoption once built; directories already adopted
this way cannot be told apart now (record set, `lease_hi` nonzero). Their block-minted IDs pass N4 and N4b and can
collide. They are the E10 population (section 7); only an audit or a reseed reaches them.

A move between two spaces of one authority (every `--control` slot move: each group is its own space) is intended;
uniqueness across them comes from the authority (section 9).

Why it survives restarts and checkpoint reclamation: it needs no record of the directory's history. It is decided by
the IDs being moved, which the move carries anyway. No durable state records a local-mint history today
[FACT-SRC]: adoption overwrites `next_lease` with the block's start (`engine.cpp:1200-1203`), the WAL is reclaimed, and
a deleted object's ID leaves the checkpoint; a rule keyed on the destination's history (for example "refuse if the
destination ever minted from its counter") would need a new persistent marker, a format change that is not proposed.

Cost: a slot that holds an object created before its directory adopted an authority never moves (it stays where it is
and keeps serving). Under `snc_server` no such slot exists on a supported path (below); for Engine-API clusters built
from earlier standalone directories, those slots are pinned. No procedure that could establish historical uniqueness
for them is proposed (none is known that survives reclamation).

Obligation for the implementation [FACT-SRC, found while checking A2]: the start check refuses a counter only when
`next_lease` itself is at or above 2^32 (`engine.cpp:1194-1196`), while a start uses leases `next_lease` to
`next_lease + n - 1` (`:1206`), and the post-replay bump uses `max_seen + 1` to `max_seen + n` (`:1389-1390`); a counter
within `n` of 2^32 would mint a lease at or above 2^32. Unreachable in practice (about 2^32 / n starts), but N4b's
boundary rests on it: the check becomes `next_lease + n <= 2^32` (and the same for the bump).

`snc_server` today [FACT-SRC]: the mover exists only under `--control` (`snc_server.cpp:1385-1390`). A directory created
under `--control` takes its space from the map (`tools/control.h:260`), whose spaces `snc_ctl init` generates
(`snc_ctl.cpp:194`), and takes a block from the control quorum at its first start before any shard mints
(`control.h:261-264`; `engine.cpp:1198-1203`), so it never minted from a counter. An existing directory started under
`--control` must hold its group's space (`snc_server.cpp:1141`). That check runs after `eng.start()`, which has already
taken a block and recorded the authority; it should run before anything is written, as N2 requires. So a counter
history reaches a `--control` group only through a directory created standalone with `--space-uuid` equal to a map's
group space: a supported interface today, refused by N1, and left by directories created before N1 (section 7). N4b
closes the move path for all of them without depending on N1.

Also observed, not a move: an Engine-API node that joins a two-group cluster with counter-minted objects in slots now
given to another group keeps them inert, and the group that serves those slots may hold its own objects under the same
IDs, so one acknowledged ID can be routed to another group's object without any move [INF from the run's setup, in
which both groups hold the same IDs before the move; the routing itself was not exercised]. On `snc_server` this needs the same supplied-UUID path as
above. Recorded in section 7; the implementation may refuse a multi-group start of a directory holding any live ID
below 2^32 (cheap, like the check at `:1381-1384`), which does not reach deleted IDs.

Evidence for SL-5 [FACT-RUN, `experiments/afr_space_lineage/pre_adoption_move.cpp`, `output_fc2a6f4.txt`, unchanged
engine; N2's founder rule checked on disk (today's engine adopts exactly as N2 proposes for these directories); N4 and
N4b evaluated as predicates; the moves run on today's engine; 3 of 3 runs alike]:

| Case | N2 founder rule | N4 comparison (revision 4) | N4b (block-minted IDs only) | The move on today's engine |
|---|---|---|---|---|
| A and B, different generated spaces, each minted the same 8 IDs from its counter (acknowledged: OK returned; A's balance 100, B's 200), both adopted one authority, slot X (A's) moved to B | both pass | admits | **refuses** | moved; the ID B acknowledged for its own object now answers with A's object (balance 100) at B |
| as above, but B deleted those objects and checkpointed before adopting | both pass | admits | **refuses** | moved; B's issued and deleted ID now names A's object |
| P5: the same adopted directories, a slot of A's holding only objects created after adoption | both pass | admits | admits | moved; the object answers at B as itself |
| P5: both groups on the authority from creation | n/a | admits | admits | moved; the object answers at B as itself |

Considered and not proposed: seeding the slot digest with the source's authority, so that the final stage's existing
digest check (`shard.cpp:4300`) fails across lineages even if a caller forges the forwarded ID. It changes the meaning
of a digest that is recorded in slot state and placement, and it refuses only at the final stage, after copy-ahead.

### Point 1: what the binding is recorded in and checked against

- **Recorded durably:** the space UUID in the superblock, every manifest and WAL header, the seed and the `Hello`; the
  authority ID in the superblock (from the space's first block, in its first superblock write), in `DIR/lease_authority`
  once a primary verified it (7.9), and, under `--control`, the space in the placement map of the same quorum.
- **Checked against the authority, not against configuration:** each block carries the authority's ID from its own
  Paxos state, and every start as primary and every promotion compares it with the directory's record (7.7). The
  configured `--lease-authority` is a second check.
- **What no authoritative store records:** for pairs on `--witness` or `--leases`, nothing outside the space's own
  directories says which authority the space belongs to; the `leases` machine stores only `next N id X`. Under
  `--control` the placement machine on the same quorum does record it. N1-N3 aim to make the local records sufficient
  by removing the supported ways to bind one space UUID to two independently founded directories. That is an
  inference, not a proof, and it does not reach the residuals in section 7. Recording each space in its authority's
  state is the alternative (D6); it would not detect a second authority either.

### Point 3: fail-closed behaviour

Every N1-N4 refusal happens before the superblock or the record changes and before any block is used. Argument for
supported configurations [INF; an argument about code not yet written, not a proof]: suppose two directories of
space S mint from blocks of two lineages. Each block was checked against its directory's record. Records reach a
directory only by its own first block, by a seed or handshake from a directory of S (which copies the record and
refuses another), or by adoption. So S has two directories that each took their record from their own block or by
adoption. Under N1 each directory that founds S was created by the generator or the map. N3 keeps a standby's
directory from minting before it is verified, so it cannot found S by E3b. N2 lets only a primary that never held a
block adopt. What remains: two founding directories of S, which needs a 128-bit collision, a copy of a directory, a
map or an authority's state, two legacy directories adopted as primaries on the operator's word, two directories
created before N1 with one supplied UUID, or a crafted request. Each is in section 7. N4 keeps objects from carrying
another lineage's IDs into S.

What the argument does not claim (Codex SL-2): N1-N4 do **not** enforce AFR-G-01 across two authority quorums that
never communicate. They remove the supported ways for a deployment to bind one space UUID to a second lineage; if two
founding directories of one space exist anyway (section 7), each with its own quorum, nothing in SNC sees it until
their directories meet (section 6).

## 5. Authority replacement (point 4)

[FACT-SRC] Today an authority cannot be replaced in place: a fresh witness set gets a new ID and every bound directory
refuses it (7.7). A witness member cannot be restored or recreated into a live quorum (`docs/PAXOS_BALLOTS.md` 9.3,
9.4; F9 not solved), so a lost minority member cannot be replaced either: the lineage continues on the remaining
majority, with less fault tolerance, until a recovering-acceptor procedure exists.

[FACT-SRC, INF] The way round it was E2: new data directories under the new authority **with the old space UUID**,
which is exactly a silently new allocation history for the space. N1 removes it. This supersedes the last migration
bullet of `AFR_LEASE_REUSE.md` 7.7 ("a new authority means new data directories (or a reseed)"): under 7.9 a reseed
across authorities is refused, and under N1 new directories are a new space. Likewise `PAXOS_BALLOTS.md` 9.3's
instruction after an F9 event, "rebuild the experimental witness set", now means abandoning every space bound to it.

Proposed rule (D4): **no authority replacement is supported.** A space whose authority lost its majority cannot start
a primary or promote (L1 already refuses without a block); its data stays on disk. Recovery needs a separately
approved procedure that proves non-reuse. None is proposed, for these reasons [INF]:

- **A floor from survivors cannot be proven.** The new authority would continue the old ID with a counter above
  every lease any member was ever given. A surviving minority acceptor may have missed chosen values; a lost node's
  `lease_hi`, a rejoin's moved-aside `.stale-` directory and IDs acknowledged asynchronously that only clients hold
  are invisible to the survivors.
- **A skip-ahead margin has no bound** (rejected as L4, `AFR_LEASE_REUSE.md` 7.2).
- **An epoch prefix** (review C) is the candidate for a future procedure: if every node refused blocks above a lower
  ceiling (say 2^55; today the ceiling is 2^56, `engine.cpp:2146`), every block ever used would be provably below it,
  and one replacement lineage could start there, as ZooKeeper's zxid epoch does. It needs a ceiling change in every
  node before any loss, and a rule that makes the replacement itself unique per space (N1's problem, one level up).
  Not proposed now: it is a mechanism for a case nobody has asked to support.

## 6. Independent initialization (point 5)

**Duplicate space UUIDs cannot be detected when two authority quorums have never communicated** [INF; no system in
section 2 claims it]. Each quorum knows only its own Paxos state, each directory only what it was given. Detecting the
duplicate would need coordination between the quorums or a registry that every authority consults before a space
binds to it. SNC has neither, and this design does not add one: a registry is itself an authority that must not be
duplicated, so it moves the question without answering it.

What SNC does instead: detection **at first contact**, which exists today (a `Hello` or a seed between the two refuses
the other authority, 7.9), and, once N1-N4 are implemented and tested, prevention of the supported ways to create the
duplicate. Where two such deployments never exchange anything, no data path inside SNC crosses them (handshakes and
seeds refuse another space or authority; slots move only under `--control`, and with N4 only within one lineage). The
effect is outside SNC, on clients and records that mix IDs from both: section 9.

## 7. What stays unresolved

| Case | Why it is not closed | Status |
|---|---|---|
| A copied or rolled-back authority state (same ID, overlapping counter) | the ID names the lineage, not its counter state | F9 and witness-state durability stay mandatory; UNRESOLVED |
| Copies of a directory, each founding or adopting on a different authority | copies are two founders nothing compares; a copy of a primary's directory already reuses IDs from its counter without any authority (E0) | outside the fault model; UNRESOLVED |
| A placement map copied into another quorum | the map is that quorum's own state | as F9; UNRESOLVED |
| Two legacy directories of one space, each adopted with `--adopt-role primary` on a different authority (E9) | needs the operator to declare a standby's disk a primary's; accepted on the operator's word when no peer answers (`docs/LEGACY_ROLE.md`) | operator statement; UNRESOLVED |
| Two directories created before N1 with one supplied UUID (old scripts), each later adopting a different authority | both are founders under N2 | migration audit (section 8); UNRESOLVED |
| A crafted request (hand-written `PLACEMENT INIT`, hand-edited superblock, record or role file) | outside every supported interface | unsupported; UNRESOLVED |
| A 128-bit random collision | probability only | accepted as negligible |
| A bound directory copied and started as a second primary on the right authority | IDs stay distinct (fresh disjoint blocks); the data diverges | R2′'s concern, not AFR-G-01 |
| An authority that lost its majority | no proof of a floor (section 5) | availability limitation (D4) |
| A lone founder whose adoption write was lost | refused by N2, no peer to reseed from | availability limitation (D2) |
| Slot moves between nodes of different lineages (Engine API; through `snc_server` only on a coincidence of move records) | N4 built (slice 6); a forged forwarded authority ID or two quorums with one ID still pass N4 | closed for misconfiguration by N4 (`test_lease_authority n4`, `test_lineage_move`); forged IDs and F9 stay outside, UNRESOLVED |
| A lone primary that never met a standby, after role loss | unchanged (AFR-R-35) | ACCEPTED LIMITATION |
| Directories that adopted a second authority after holding another's blocks with record 0 (pre-7.7, adopted before N2 exists) | their block IDs pass N4 and N4b; nothing on disk tells them apart | UNRESOLVED; audit or reseed (E10) |
| N4 and N4b against a hostile admin-port caller | the peer's authority and the moving objects arrive over the unauthenticated admin port; a caller can assert a matching authority | open: depends on admin-port authentication (AFR-F-02, AFR-G-40); N4 is a misconfiguration check (AFR-G-64 sense) until then |
| Cluster admission of independently founded directories whose historical IDs may overlap (counter IDs, including deleted and checkpoint-reclaimed ones, so live objects alone prove nothing) | N4b covers only the moving objects; it does not solve join-time aliasing | UNRESOLVED. **Implementation prerequisite** (Codex final review): before the complete scheme is built, a fail-closed cluster-admission rule for such directories, or a separate owner decision that limits the supported configuration. Recorded only; not designed here. Designed in `docs/AFR_CLUSTER_ADMISSION.md` (AD); owner ACCEPTED as design 2026-12-17 11:22 UTC (`docs/handoff/AD_Owner_Decision.md`); not built |
| IDs minted from a counter before adoption, in an Engine-API cluster built from earlier standalone directories | moves of their slots refused by N4b; the IDs stay where they are, and the join itself can leave one acknowledged ID routed to another group's object (section 4, N4) | moves: closed by N4b (slice 6); join-time aliasing: UNRESOLVED (Engine API; on `snc_server` only through a supplied UUID equal to a map's space, which N1 refuses) |
| A standalone primary (no lease source), after role-file loss or damage | starts today through the start barrier; under N3 refused, with no supported way back: no durable state tells it from a former standby's directory (section 4, N3) | NEW LIMITATION, needs cody's acceptance (D7); a format change could lift it for new directories (D8, not proposed now) |

## 8. Migration implications

- **No format change.** N1-N4 are refusals; N1 needs one in-memory `Engine::Config` provenance field.
- **N4b pins slots with pre-adoption objects:** a slot holding any ID below 2^32 never moves. No supported `snc_server`
  cluster has such slots (section 4, N4); Engine-API clusters assembled from earlier standalone directories do.
- **N4 changes the admin move verbs:** `MOVE SEAL` and `MOVE STAGE` carry the peer's authority, export and stage answers
  report the node's own. The driver (`snc_ctl move`) and the nodes must be upgraded together; an old driver's request is
  refused as malformed and its move stops before anything is written (it can be aborted and rerun). Engine-API callers
  pass the peer's reported authority to `seal_slot` and `stage_slot`.
- **Existing spaces are unchanged** and keep their UUIDs; N1 applies only to new directories. SNC cannot find spaces
  already created twice with a supplied UUID on different authorities (section 6). Operators list each space's UUID
  (`HEALTH`, `uuid=`) and authority (`snc_ctl ... lease-authority`, or the node's `--lease-authority`) once and check
  for duplicates by hand.
- **N2 refusals (reseed from a verified peer):** directories from before 7.7 that hold blocks; directories whose
  superblock an old binary wrote back (7.7 already says never run an old binary afterwards; with N2 a downgrade that
  wrote back a lone primary's superblock leaves it unable to start); a lone founder whose adoption write was lost. If
  no member of a space has a record, the space cannot start. Whether any deployment holds such directories is not
  known (UNRESOLVED); the ones known are lab and test directories.
- **N3:** a standby's directory started standalone, without an authority, is refused. So is **every standalone
  primary whose role file is lost or damaged** (section 4, N3): today it restarts through the start barrier; afterwards
  it has no supported way back, and its data is reachable only from a copy taken before the fault. Besides a damaged
  filesystem or an operator deleting the file, two ordinary events reach this state: a restore from a backup or copy
  that left out `DIR/role` (permanent, like the loss), and any `open()` error other than ENOENT on the role file
  (EACCES, EMFILE), which `read_role` reads as damaged (`engine.cpp:188-191`; it clears once the cause is fixed). This touches every
  standalone deployment (Profile A, `docs/EXPERIMENTAL_BASELINE.md`; the Rust engine when it gains replication), not
  only replicated ones. It costs nothing until a role file is lost, and then it costs the node: an outage with no
  repair path in SNC, though the data on disk is intact. Tests that remove or damage a standalone primary's
  role file and expect it to start change with it [HYP: the role file is removed or damaged only in
  `tests/test_fail_closed.py` and `tests/test_lease_authority.cpp`, whose cases run under a control plane or with lease
  blocks; not checked case by case, the implementation slice checks again].
- **A primary's disk replaced while its peer is gone.** Today an empty directory can be recreated as the space's
  primary with `--space-uuid` (or `--rejoin --space-uuid` with the peer unreachable) on the same authority, which is
  harmless for IDs since the authority's blocks stay disjoint. N1 refuses it (N-2) and there is no supported way back:
  the space continues only from a surviving member's directory.
- **Pair bootstrap and `--rejoin`.** Every pair harness and the supervisor pattern start the standby first and then
  node 0 with `--rejoin ... --space-uuid U` on an empty directory, so node 0 creates U from the supplied value (E6).
  N1 refuses that. The new order: start the primary without `--space-uuid`, read its generated UUID, then start the
  standby with it (or seed it). For `--rejoin` afterwards the recommendation is that it compares against the UUID in
  its own directory when one exists, so a supervisor's command line stays the same after bootstrap; the first start
  is a separate step. `docs/REPLICATION.md` ("no configuration changes", the failover section) and the usage comment
  at `tools/snc_server.cpp:102-106` change accordingly.
- **Files that start a new primary with a supplied UUID** [FACT-SRC, grep plus imports]: `tests/test_async_failover.py`,
  `test_lease_witness.py`, `test_afr_r33.py`, `test_health.py` (its pair helper is used by `test_sync_readiness.py`,
  `test_baseline_retry.py`, `test_ckpt_failover.py`, `test_ready_order.py`), `test_baseline_ha.py`,
  `test_index_wire.py`, `test_startup_errors.py` (E5 start; E4 is a parse test and is unaffected),
  `test_cluster_shards.py` (K7, a standalone primary: drop the flag); `bench/run_promotion.py`, `run_replication.sh`,
  `run_standby_reads.py`, `run_failover.py` (imported by `run_retries.py`), `conventional/run_replication.py`,
  `snc_bench.cpp`; `experiments/afr_r33_torn_group/standby_divergence.py`; the C++ tests that set `init_uuid` on
  primaries (`test_replication`, `test_afr_r33`, `test_create_ids`, `test_lease_authority`, `test_cluster`,
  `test_xnode`). Where the standby is started with the same flag it keeps the flag, but the value becomes the
  primary's generated UUID and the primary starts first. `bench/profile_check.py:78` only lists flag names;
  `bench/lab/lab.py` is unaffected (`--control` nodes take the map's space). Docs to change: `docs/REPLICATION.md`
  ("start new on both sides", failover section), `docs/CLUSTER.md` (the static-cluster example with `--space-uuid U0`).
  Recorded results are not rerun or changed.
- **Mixed versions:** an old binary enforces none of N1-N4. Upgrade every node before creating a new space; never run
  an old binary afterwards.
- **Rust engine:** standalone only, no authority (`rust/README.md`); N1 and N3 apply when it gains replication.

## 9. Namespace boundary (point 6)

AFR-G-01 guarantees uniqueness within a space; different spaces may hold identical ObjectID bytes. RL-B's
different-space variant shows it: two independent deployments issued the same 8 IDs bitwise, each in its own space
[FACT-RUN]. That is not a violation of AFR-G-01.

A finding that point 6's wording has to account for [FACT-SRC]: in a `--control` cluster each group is its own space
(`docs/CLUSTER.md`: "A group is one space"; `snc_ctl init` gives each group its own random UUID), and a slot move
carries objects to another group's space **with their ObjectIDs** (`docs/MIGRATION.md`: objects keep their IDs). So
an object's space UUID changes when its slot moves, and uniqueness across a cluster's spaces comes from the one
authority (A1, L1-C, L1-D), which is stronger than AFR-G-01's wording and is what moves need. Static `--cluster`
groups (no `--control`) cannot move slots through `snc_server`, so for them the space UUID is stable.

The qualifier that external identity must carry where IDs from more than one deployment can meet (a client of
several deployments, exports, logs, audit records) is a decision (D3), because the literal reading of point 6 (the
space UUID) gives a moved object a new external name:

| Option | Stable across slot moves | Note |
|---|---|---|
| (a) the space UUID, as point 6 says | no, under `--control` | exact for pairs, standalone nodes and static clusters |
| (b) the cluster's `cluster_id` for a `--control` cluster, the space UUID otherwise | yes | the cluster's groups share one lineage |
| (c) the lease authority ID | yes | the actual uniqueness domain under the premise; stable because replacement is unsupported (D4); a 64-bit value, and standalone spaces have none |

Recommendation: (b). Today the wire carries no qualifier (create and lookup answers carry the ObjectID only,
`include/snc/wire.h`) and `net::ClusterClient` talks to one cluster; no code change is proposed. The rule applies to
clients and to external records.

## 10. Decisions for cody (each separate, one recommendation each)

Decided 2026-12-14 20:05 UTC by cody: the recommendations below, D1-D7 yes and D8 no, as design directions only
(`docs/handoff/SPACE_LINEAGE_D1_D8_Owner_Decision.md`); AFR-R-45 (PR #289) must be fixed before N3 is implemented.

Each row is its own owner decision. Accepting or merging this document decides none of them, and none authorizes any
implementation; a yes to one row is a yes to that row only (Codex SL-2). Rows D1-D6 keep their numbers from revision
2; revision 3 splits N3 out of D1 into D7, because N3 carries the standalone limitation, and adds D8.

| # | Decision | What a yes changes | Recommendation |
|---|---|---|---|
| D1 | Adopt N1: a space UUID is created once; a directory that can mint never takes a supplied UUID; `--space-uuid` stays for standbys | the established pair bootstrap (standby first, then `--rejoin --space-uuid` on an empty directory) becomes primary first; supplied UUIDs on primaries are refused; a primary's replaced disk can no longer be recreated while its peer is gone (section 8) | **Yes.** It closes E2, E6 and the E12 way round with refusals only |
| D2 | Adopt N2: only a founder that never held a block adopts an authority by its own block; everything else with no authority on record is reseeded | new permanent refusals: a lone founder whose adoption write was lost, and a lone primary whose superblock an old binary wrote back, cannot start | **Yes.** The alternative trusts a directory whose history cannot be shown |
| D3 | External identity qualifier: option (b) of section 9 (cluster ID for a `--control` cluster, space UUID otherwise), as a rule for clients and external records, no wire change | point 6's wording is refined for `--control` clusters | **Yes** |
| D4 | No authority replacement; a space whose authority lost its majority stays unable to mint until a proof-carrying recovery procedure is separately approved; none proposed (the epoch-prefix idea recorded for later) | recorded as an availability limitation; supersedes 7.7's replacement bullet (section 5) | **Yes** |
| D5 | Adopt N4 (revision 4): a slot moves only between nodes that record the same lease authority; each side compares the peer's reported authority with its own record before writing anything; a node with no recorded authority takes part in no move; and (N4b, revision 5) only IDs minted from blocks move | two Engine move calls gain an argument; the admin verbs `MOVE SEAL`/`MOVE STAGE` gain a field (driver and nodes upgraded together); legitimate moves under one control quorum unchanged; slots holding objects created before their directory adopted an authority never move | **Yes** |
| D6 | Point 1 outside `--control`: accept the space's own durable records plus N1-N3 as the binding, instead of an authority-side space registry (a witness-state change that still could not detect a second authority) | the binding stays local; two quorums that never communicate stay undetected (section 6) | **Yes**, with its limits stated in section 4 |
| D7 | Adopt N3 and **accept the new standalone limitation**: a directory that may hold a standby's records (role `standby`, damaged, or missing and tracked) never starts as a primary without a verified authority, with or without lease blocks; so a standalone primary whose role file is lost or damaged is refused for good | closes E3b; every standalone primary loses today's recovery from role-file loss, including a restore that left out the role file (section 4, N3; section 8) | **Yes, as a research-stage safety choice, with its cost accepted explicitly.** No durable state tells such a directory from a former standby's, and a guess is what SL-1 item 5 excludes. The cost is real, not negligible: one missing or damaged small file (a filesystem fault, an operator's mistake, a backup or restore that skipped it) makes a standalone node's whole data set unservable by SNC, with no repair path, though every object is intact on disk; for a standalone deployment that is an outage that lasts until data is restored from elsewhere, and every write acknowledged after that copy is lost to clients although it is durable on disk: a non-crash fault then costs acknowledged data, which LOCAL_DURABLE otherwise keeps. There is no operator override (`--adopt-role primary` covers only untracked legacy directories), and none is proposed. The replicated lone primary already has the same limitation (AFR-R-35) |
| D8 | A superblock flag "founded as a primary, never a standby" (section 4, N3) that would let a standalone primary created after it ships recover from role-file loss | a persistent-format change (one flag bit); directories created before it keep D7's limitation | **No for now.** Record it; revisit if a standalone deployment needs role-file-loss recovery. It lifts D7 for new directories, but not under a lost superblock write followed by role loss (section 4, N3), so it is not full provenance |

Dependencies (second review): the rows are separate decisions, but some recommendations hold only together.

| Decision | Holds alone? | Depends on |
|---|---|---|
| D1 (N1) | closes E2 and E6 only | D7: without N3 a standby created with a supplied UUID can still found the space (section 4, N1) |
| D2 (N2) | no | D7: without N3 an E3b directory reaches role `primary` and passes N2 as a founder |
| D3 | yes | none |
| D4 | yes | none |
| D5 (N4) | yes | none; if declined, E15 stays open (Engine API; through `snc_server` only on a coincidence of move records, section 4, N4) |
| D6 | no | D1, D2 and D7: the local records suffice only with N1-N3 in place |
| D7 (N3) | yes | none; if declined, E3b stays open and D1, D2 and D6 lose part of their coverage; no alternative that closes E3b is known |
| D8 | no | D7 (it only narrows D7's limitation), and it does not survive a lost superblock write (section 4, N3) |

The proposed RL-B classification below holds only if D1, D2, D5 and D7 are all accepted.

RL-B: after Codex's review and the implementation tests below, the proposed classification is that the same-space
variant is closed for supported configurations by N1-N4, the different-space variant is not an AFR-G-01 violation
(section 9), and the residuals are those in section 7. **RL-B stays UNRESOLVED until then.** Implementation of N1-N4
would be one bounded C++ slice and needs its own authorization.

## 11. Test requirements (for the implementation; N1's built, section 13)

The RL-B reproduction is preserved as recorded evidence (`experiments/afr_role_loss/offline_promotion_l1f.cpp`,
`output.txt`, `output_impl.txt`, `output_fc2a6f4.txt`). Under N1 its primaries can no longer take the shared `kUuid`,
so the implementation rebuilds its scenarios with generated UUIDs (A's primary generated; B's primary generated; D
given B's UUID) and keeps the old file as the before-state. `test_lease_authority` (`identity`, `two_authorities`,
`cluster`, `pair`, `role_loss`) and `test_lease_witness.py` keep every case and outcome; their setup changes from
supplied to generated UUIDs for primaries.

Positive (must keep working):

- P1 a new primary without a supplied UUID creates a space; its first superblock records the block's authority.
- P2 a standby given `--space-uuid` and no seed handshakes, records the authority, and is promoted: in place with no
  restart after the handshake, in place after a standby checkpoint (`next_lease` above 2^32), and offline after a
  restart.
- P3 a seeded standby, a reseed, `--rejoin` with a primary peer, and `--rejoin` on an existing directory after
  bootstrap with an unchanged command line.
- P4 a copy of a stopped primary's directory started as its standby.
- P5 (N4b must keep it) `--control`: `snc_ctl init`, nodes create directories with the map's space, a slot moves, IDs distinct; the
  same through the Engine API with both groups on one authority (shown on today's engine by
  `cross_lineage_move.cpp`: moved, 64 new IDs distinct), and moves continue after an authority-preserving restart; a move whose destination primary is killed and its standby
  promoted between copy-ahead and the final stage completes; a group that adopted its authority by N2 and one that
  recorded it by handshake move slots between them; in-memory Engines on one authority move.
- P6 a standalone primary (generated UUID) adopts an authority once (N2 allows it), then restarts on it.
- P7 restart, failback, offline promotion: unchanged results.
- P8 a directory created before N1 with a supplied UUID still starts.
- P9 a standalone primary with its role file intact restarts (any number of times), and one whose role reads
  `primary` after a barrier start (written before N3) restarts.

Negative (each refused before anything is written, the directory unchanged byte for byte; each with a mutation that
removes the check and makes the test fail):

- N-1 **RL-B same space at its root:** B's primary created with A's space UUID (`init_uuid`; `snc_server
  --space-uuid`): refused. With N1 removed: 8 of 8 reissued.
- N-2 `--rejoin` with an empty directory: peer unreachable, peer a standby, peer serving another UUID: refused; without
  `--space-uuid`: refused (rejoin needs the UUID to compare).
- N-3 the map exception: static `--cluster` with `--space-uuid` refused; an Engine with `placement_sync` set but no map
  provenance refused; `--control` with a `--space-uuid` that differs from the map refused.
- N-4 N2: a record-0 directory that held a block (`lease_hi != 0`; `next_lease >= 2^32`; its own ID at or above 2^32
  in the WAL), offered a block by another authority above its use: refused, and a second start is refused too (the
  refusal recorded nothing). A former standby with the verified file is not refused (P2).
- N-5 the 7.7 checks unchanged: another authority's block for a recorded directory, at start and at promotion.
- N-6 RL-B different space, rebuilt with generated UUIDs: 8 of 8 bitwise-equal IDs in different spaces, asserted as
  allowed, with every cross-space handshake and seed refused.
- N-7 **E3b** (review A's run): a standby created naming B, never connected, restarted without `--standby` and without
  an authority: refused. With N3 removed: it starts, adopts B later, 8 of 8 reissued.
- N-8 **N4 (SL-4):** two Engines of one two-group cluster on authorities with overlapping counters, placement
  callbacks supplied to both: the first `stage_slot` (copy ahead) and `seal_slot` are refused, nothing staged, the
  source not sealed, slot ownership and placement unchanged; also for an empty slot (seal first); the driver refuses
  before `PREPARED` and, given a node's lineage refusal, aborts instead of retrying; the same through `snc_server` admin verbs with the
  driver forwarding each side's report, and with a request that omits the field. With the comparison removed
  (revision 3's callback-presence gate left in place): the move completes and the destination's next mint into the
  slot aborts, "ObjectID minted twice" (today's engine, `experiments/afr_space_lineage/cross_lineage_move.cpp`, 3 of
  3). A node with record 0: every move call refused.
- N-12 **N4b (SL-5):** two standalone directories with different generated spaces mint the same IDs from their
  counters (acknowledged), both adopt one authority by N2, and a slot holding such an ID moves through the Engine API:
  export and stage refused before anything is written, nothing staged, the source not sealed, the driver aborts; again
  after the destination deleted those objects and checkpointed. With N4b removed (revision 4's comparison left in
  place): the move completes and the destination's acknowledged ID, and in the second case its deleted issued ID, name
  the source's object (today's engine, `experiments/afr_space_lineage/pre_adoption_move.cpp`). A slot whose objects
  were all created after adoption moves (shown on today's engine by the same program). The check covers entries
  without payload (a request with a `have` list) and the final export, including an object created during copy-ahead.
  A counter within `n` leases of 2^32: the start refused.
- N-9 **standalone role loss (SL-1, D7):** a standalone primary with objects, its role file removed, and again damaged,
  started without a lease source: refused, the directory byte for byte unchanged and refused again on the next
  start; no role file written. With N3 removed: it starts and writes role `primary` (today's behaviour). Built from
  `experiments/afr_space_lineage/standalone_role_loss.cpp`, which runs today's outcome on the unchanged engine and
  shows N3's only as the proposed gate's predicate; the implementation test must run the real gate and check the
  directory unchanged.
- N-10 the provenance table of section 4 as an assertion: a standalone founder with its role file lost, and a verified
  standby with its role and verified files lost, refused alike. With an exception keyed on the history file added,
  the standby starts (the mutation the test must catch). Two more histories, not yet run: a standby holding replicated
  objects (refused standalone today by `:1194-1196` or `:1381-1384`, and by N3 with an authority), and the P6 catch-up
  standby of section 4 (a founder's pre-adoption IDs only, `next_lease` 1, record 0), refused; with an exception keyed
  on "holds data, every ID below 2^32" added, the P6 catch-up standby starts.
- N-11 a lone founder whose adoption write was lost (record 0 again, its own block IDs in the WAL): refused by N2, and
  again on the next start (C6; an availability limitation, D2).

## 12. Adversarial reviews

### 12.1 Revision 1

Three independent reviewers (Opus subagents), each told to break the design: A (entry paths, ran code against
`fc2a6f4`), B (claims and prior art, fetched the sources), C (bypasses, over-breadth, tests; read-only).

| # | Finding | Kind | Disposition |
|---|---|---|---|
| A1, B1 | a never-verified standby's directory restarted as a standalone primary, then given a second authority: 8 of 8 reissued (A ran it, engine-level) | BREAK | N3; E3b; N-7 |
| A2 | Engine-API slot import between static groups on different authorities: "ObjectID minted twice" (A ran it) | BREAK (Engine API only) | N4; E15; N-8 |
| C1 | two legacy directories of one space adopted as primaries on different authorities | BREAK (needs an operator misstatement) | section 7 residual, E9 |
| C5 | N2 as worded refused the ordinary promotion (standby record 0; its checkpoint raises `next_lease` above 2^32) | OVER-BROAD | N2 redefined: own mints only; the verified file excludes standbys; P2 variants |
| C3 | N2's WAL condition, checked where today's post-replay check sits, would record the adoption before refusing it | GAP | N2 evaluated before the block; N-4 checks a second start |
| C2 | the map exception was not keyed to anything the Engine can see | GAP | provenance field; N-3 |
| C6, A6 | N2 refuses a lone founder after a lost adoption write, and a downgrade write-back; directories created before N1 with one supplied UUID can each found | OVER-BROAD / GAP | sections 7, 8, D2 |
| C7 | `--rejoin` bootstrap and the supervisor pattern break under N1 | OVER-BROAD | section 8 (new bootstrap order; rejoin compares its own directory's UUID) |
| C8, A7, B11 | migration list incomplete (imported pair helpers, docs) | GAP | section 8 |
| C10 | an epoch-prefix recovery needs no surviving floor | GAP | section 5, recorded for later |
| C11 | section 5 did not reconcile with 7.7's replacement bullet, PAXOS 9.3, minority loss | GAP | section 5 |
| C12 | tests said "unchanged" while N1 refuses their setup | GAP | section 11 |
| A3 | E3's mechanism was 7.8's (superseded): a standby's record stays 0 until the next start reads the verified file | GAP | E3 corrected |
| A4, C14 | stale line numbers | GAP | corrected |
| A5 | "a record is set once" has exceptions (standby entry removes the file; old-binary write-back; R-23 fallback) | GAP | N2's definition; section 8 |
| B1' | the section 4 argument was called a proof and ended with ∎; it argued about code not written | OVERCLAIM | relabelled an argument, INF |
| B2 | "two mints under one lineage never collide whatever happens to local state" ignores G-02 and copies | OVERCLAIM | section 1 narrowed |
| B3, B4 | Kafka misread (the "no worse than" con belongs to a rejected alternative; pre-KIP the operator supplies `--cluster-id`); "never by hand" contradicted by Ceph and Kafka | ERROR | section 2 corrected |
| B5 | Ceph daemon check, CockroachDB refusal, ZooKeeper and absence claims mislabelled | OVERCLAIM | relabelled |
| B6 | etcd: IDs are 8 bytes of SHA-1; the quote's scope; rafthttp citation | nit | corrected |
| B7 | "premise" could read as a precondition that excuses a breach | ERROR (risk of weakening) | AFR-G-01 row: a space with two lineages is a violation, not a case outside it; AFR-R-34 row points here |
| B8 | "prevention by construction" claimed for unbuilt code; detection at first contact omitted | OVERCLAIM | section 6 |
| B9 | point 1 only partly met outside `--control` | GAP | D6 |
| B10 | D3 contradicted point 6's literal wording without saying so; static clusters | GAP | section 9 options, D3 |
| B12 | the RL-B rerun had no committed output | GAP | `experiments/afr_role_loss/output_fc2a6f4.txt` |

Not run: N2-N4 were not emulated on the engine; the E3b and E15 breaks were run by reviewer A against the unchanged
engine (its programs were not kept). No review round was run on revision 2; Codex reviewed it (HOLD, SL-1 to SL-3).

### 12.2 Revision 3 (Codex SL-3)

Kind of reviewers: two subagents of a different model from revision 1's (Claude Sonnet; revision 1's were Claude
Opus), each told to break the design and to report unresolved cases as unresolved. They are not independent of the
author's vendor; Codex's review remains the independent one. Reviewer D read the code and ran the SL-1 experiment
(attacking the provenance finding, N3, the D8 idea and the experiment); reviewer E read the document against the code
and the revision-1 counterexamples, read-only.

| # | Finding | Kind | Disposition |
|---|---|---|---|
| D1 | no durable distinguisher found; the strongest candidate ("holds data, IDs below 2^32, no record") is defeated by a founder that adopted (P6) and a standby that caught up by handshake | no-break | section 4 records the defeating history; N-10 |
| D2 | N3's marginal refusal of former standbys covers only directories without block IDs (today's `:1194-1196` and `:1381-1384` refuse the rest); its full cost falls on founders | GAP | section 4, cost part 1 |
| D5 | `read_role` reads EACCES/EMFILE as damaged; a restore without `DIR/role` is permanent like the loss | GAP | section 8, D7 |
| D6 | the D8 flag is read back from the older superblock copy after a lost standby-start commit | BREAK (of D8) | D8 qualified: not full provenance; recommendation stays no for now |
| D7-D9 | D8 must refuse an intact role `standby` whatever the flag; old binaries and unstarted copies keep the flag; set only at a primary's creation | GAP / nit | section 4 (D8 text) |
| D11 | the experiment shows N3's outcome as a predicate, not a run | OVERCLAIM | section 4 and N-9 reworded |
| D12 | the provenance run omits a standby holding objects and the P6 catch-up standby | GAP | N-10 (not run) |
| E1, E2, E3 | N2's and N1's coverage, D6 and the RL-B classification depend on D7 (and D1, D2, D5) without saying so | OVERCLAIM | section 4 (N1, N2), dependency table in section 10 |
| E4 | the header claimed a second pass that section 12 did not hold | CONTRADICTION | this section |
| E5 | N1 refuses recreating a replaced primary disk while the peer is gone | GAP | section 8, D1 |
| E10 | C6 (lone founder after a lost adoption write) had no test | GAP | N-11 |
| E11 | E15 stays open if D5 is declined | GAP | section 10 table |
| D4, D10, E6-E9, E13, E14 | no path for a standby's directory to start unverified under N3; the standalone limitation stated consistently; role-file durability; code references; SL-2 wording | no-break | none |

### 12.3 Codex's final re-review of revision 3 (SL-4)

| # | Finding | Kind | Disposition |
|---|---|---|---|
| SL-4 | revision 3's N4 refused Engine-API moves only without a placement callback; the callback is caller-supplied and the move calls compare no authorities | BREAK (confirmed by run) | `cross_lineage_move.cpp` on today's engine: two Engines on authorities `a1` and `b2`, both with placement callbacks, the revision 3 gate allows the move, the move completes and the destination's next mint aborts on "ObjectID minted twice" (3 of 3); the same Engines on one authority move with distinct IDs. N4 rewritten: each side compares the peer's reported authority with its own superblock record before writing anything (section 4, N4); D5, N-8, P5, sections 7, 8 |
| SL-4 (snc_server) | not raised by Codex: `snc_server`'s per-node check of the move against its own quorum's placement compares neither groups nor authorities | GAP (found while answering) | section 4, N4; the comparison goes into the Engine and the admin move verbs |
| D7 wording | the standalone limitation must not read as negligible | wording | D7 row and section 8 state the outage |

Adversarial pass on revision 4's N4 (one Claude Sonnet subagent, told to break it; it ran the experiment): no
cross-lineage path found on a supported route (placement adoption, activation, unseal, seed, promotion checked). Gaps
applied: an empty slot's move seals first, so `HAVE`/`ROLE`/`INFO` report the authority and the seal is gated
(OVERCLAIM fixed); a lineage refusal must abort the move, not loop in `PREPARED` (liveness); in-memory Engines discard
the taken authority today; the comparison must read the published record; pre-adoption IDs are not covered (section 7
residual); P5 gains failover-mid-move, N2-adopted vs handshake-recorded groups, in-memory.

### 12.4 Codex's re-review of revision 4 (SL-5)

| # | Finding | Kind | Disposition |
|---|---|---|---|
| SL-5 | N4's authority comparison admits moves of IDs minted from a counter before adoption | BREAK (confirmed by run) | `pre_adoption_move.cpp` on today's engine, Codex's six steps: admitted by N4, the destination's acknowledged ID (and a deleted issued one) then names the source's object; rule N4b (only block-minted IDs move), decided by the moving IDs, so it needs no history and survives restarts and reclamation; N-12; P5 kept (run) |
| SL-5 (snc_server) | the `--control` space check runs after the start has taken a block; a counter history reaches a `--control` group today through a supplied UUID equal to a map's space | GAP (found while answering) | section 4, N4b; N1 closes the supplied-UUID path; the check moves before start |
| SL-5 (A2) | a counter within `n` leases of 2^32 mints a lease at or above it | GAP (found while answering) | obligation in section 4, N4b; N-12 |
| SL-5 (join) | an Engine-API cluster joined by directories with counter IDs can route one acknowledged ID to another group's object without a move | GAP (found while answering, INF) | section 7, UNRESOLVED for the Engine API |

Adversarial pass on N4b (one Claude Sonnet subagent, told to break it; it ran the experiments): a block-minted ID can
still collide when a pre-7.7 directory that held another authority's blocks with record 0 already adopted the current
one (BREAK of the sufficiency argument for that population, INF, not run): recorded as an exception and a section 7
row, UNRESOLVED. Gaps applied: the non-final export skips undurable objects, so the refusal is guaranteed before the
final export, not every copy-ahead; the check must cover entries without payload; AFR-G-02 stated out of scope; P5's
"adopted, post-adoption slot" case added to the run. No break found for counter IDs moving or aliasing outside
export and stage, counters crossing 2^32 (obligation confirmed), seeds, or the `snc_server` claims.

### 12.5 After the merge (Duet, outside reviewer, relayed by cody 2026-12-14 19:05 UTC; judgment, not run; only a summary was available)

| # | Finding | Kind | Disposition |
|---|---|---|---|
| Duet 1 | N4's check trusts a value relayed over the unauthenticated admin port | holds (FACT-SRC: the value is forwarded by the driver, `tools/migrate.h:220-259`; no admin authentication, AFR-G-40 ABSENT) | N4 stated as a misconfiguration check (AFR-G-64 sense); section 7 open item; authentication left to the security spec |
| Duet 2 | D7 costs more than the doc said | holds in part (INF): the doc named the outage, but not that writes acknowledged after the last copy are lost to clients, nor that no operator override exists | D7 row; Duet's own detail not seen |

Revision-1 counterexamples and their tests after revision 3: A1/B1 (E3b) N-7 and D7; A2 (E15) N-8 and D5; C1 operator
misstatement, no test (section 7); C2 N-3; C3 N-4 second start; C5 P2; C6 N-11; C7 N-2 and P3. None was run against
N1-N4, which are not built; A1/B1 and A2 were run by reviewer A on the unchanged engine.

## 13. Implementation

Built under cody's build go of 2026-12-18 (`docs/handoff/AD_Owner_Decision.md`), one slice per PR.

| Slice | What | Where | Tests |
|---|---|---|---|
| 3 (N1) | A start with `init` on a directory with no superblock, not as a standby, refuses a nonzero `init_uuid` unless `init_uuid_from_map` says it came from the placement map; checked first in `recover()`, before the directory or any file is created and before any authority call, and again where the superblock is created (the read before the lock and the one after can disagree). `init_uuid_from_map` is set only by `control::apply`. `snc_server`: an explicit all-zero `--space-uuid` (the engine's "none given") is refused at parsing; `--space-uuid` with `--control` is refused before the map is fetched or stored; `--rejoin` compares against the UUID in its own directory when it has one (another `--space-uuid` is refused), and on an empty directory needs `--space-uuid` and starts only as the standby of a primary serving it (otherwise the engine's N1 refusal) | `src/core/engine.cpp`, `include/snc/snc.h`, `tools/control.h`, `tools/snc_server.cpp` | `test_lease_authority n1`: N-1 (B's new primary with A's space on an authority that gives A's blocks: refused, files and authority calls unchanged), N-3 (a supplied UUID with `placement_sync` and without), P5 (the map's UUID creates the space), P8 (a directory created with a supplied UUID restarts with the same command line), a standby takes a supplied UUID, a superblock present at the first read and gone at the creating one (held on a locked WAL file) is refused. `test_space_n1`: S1-S3 (`--space-uuid` on a new primary, a new static `--cluster` member, with `--control`; an all-zero one, with `--control` and without), S4 (N-2: `--rejoin` on an empty directory without `--space-uuid`, and with it against an unreachable peer, a standby, a primary of another space), S5 (`--rejoin` on an existing directory with another `--space-uuid`), S6 (an empty directory rejoins a primary of its `--space-uuid` as its standby: the line printed after the engine started names that space and the standby role); each refusal leaves the directory absent or unchanged |
| 4 (N2) | A lease-block start as a primary of a directory that is not new and has no authority on record (superblock record 0 after the verified file is read) is refused if it held a block: `lease_hi != 0`, `next_lease >= 2^32`, or any checkpoint image or WAL record whose ID lease is at or above 2^32. Checked after the former-standby (L1-F) gate and before the role write, the authority call and any superblock write | `src/core/engine.cpp` | `test_lease_authority n2`: N-4 (record 0 with `lease_hi` set, with `next_lease` above 2^32), N-11 (block IDs in the WAL, in the checkpoint, in the checkpoint with the WAL's prefix reclaimed and a later record surviving, a deleted ID only in a segment the checkpoint covers, one ID at lease 2^32 exactly, one block ID only in the oldest surviving segment, with a newer segment after it and none in the checkpoint (the prefix before it reclaimed by a checkpoint taken before the block ID), added in slice 5 for Duet's reviews), each refused untouched with zero authority calls, twice; the same directory starts as a standby, and without lease blocks is refused (by N3 since slice 5); P1 (a new primary adopts) and a founder whose first start recorded nothing adopts. `identity` and `pair`: a directory that took blocks before identities, adopted as a legacy primary or not, is now refused (section 8) |
| 5 (N3) | The former-standby gate (role `standby`, malformed, or missing in a role-tracked directory, not legacy: no start as a primary without a verified authority) no longer needs lease blocks: a standalone node is held to it too | `src/core/engine.cpp` | `test_lease_authority n3`: a never-verified standby's directory with its role intact, gone or damaged, refused untouched with and without lease blocks (E3b); a standalone counter primary with its role gone or damaged refused untouched (D7's cost), intact it restarts and serves; a verified standby's directory without data starts standalone. `n2`'s N-4 directory without lease blocks now gets the N3 refusal |
| 6 (N4, N4b) | `seal_slot` and `stage_slot` take the peer's lineage (`peer`); the node's own is `Engine::lineage()` (the published superblock record; an in-memory Engine keeps the authority of its first block). Refused with the new status `E_LINEAGE`, before anything is written: a seal or stage whose peer differs from the node's lineage, or when the node's is 0; an export by a node with lineage 0; a stage any of whose entries (with or without payload) has an ID lease below 2^32; an export of a slot holding any live counter-minted object, durable or not, at every export (copy ahead and final: the source's option in section 4). `SlotReport.authority` reports the lineage. Admin verbs: `MOVE ROLE` answers `ROLE r EPOCH AUTHORITY`; `MOVE SEAL` takes the destination's authority and `MOVE STAGE` the source's (`authority=HEX`, after the epoch); `OBJS` answers carry the exporting node's after the digest; `INFO`, `SEAL` and `STAGE` reports end with `authority=HEX`; a request without the tagged field, or with a list count that is not a whole number, is `NO bad request`. Driver: before `PREPARED` it compares the two groups' primaries' ROLE authorities and returns `REFUSED lineage: ...` (no move recorded); an export, stage or seal answered `NO E_LINEAGE` aborts the move instead of retrying (`ABORTED ... E_LINEAGE`). `snc_ctl` exits 1 for both | `include/snc/types.h`, `include/snc/snc.h`, `src/core/engine.cpp`, `src/core/shard.cpp`, `tools/migrate.h`, `tools/snc_ctl.cpp` | `test_lease_authority n4`: N-8 (two groups on two authorities: copy-ahead stage refused with nothing staged, seal refused with the slot unsealed and serving, an empty slot's seal refused); a record-0 node refuses seal, export and stage; each refusal reports the refusing node's authority and slot; in-memory Engines on one authority move a slot holding an ID at lease 2^32 exactly, and the stage reply reports the authority; N-12 (a counter ID in the slot: non-final export refused with no objects, also while the counter IDs' latest versions are not durable, and the final export; a stage with a counter entry, with or without payload, alone, first, in the middle or last, refused with nothing staged; a slot of block IDs moves). `test_lineage_move` (real `snc_server` nodes and `snc_ctl`): verbs (a move held at PREPARED: SEAL and STAGE naming another authority answer `NO E_LINEAGE`, without the field `NO bad request`; nothing sealed or staged; the move then completes), refused (group 1's primary reporting another authority: `REFUSED lineage`, no move recorded, the stand-in asked only ROLE), abort (the same authority but the stage refused `E_LINEAGE`: `ABORTED`, one stage sent, the source serving), zero (both groups report no authority: refused), resume_seal, resume_stage, resume_final (a move held at PREPARED on an empty slot or one with objects, or at SEALED, then group 1's primary replaced by a node on another authority: the driver carrying the move on sends the source the destination's authority and the stand-in the source's, and aborts on the source's seal refusal, the copy-ahead stage refusal and the final stage refusal; the source serving again). Every case checks `snc_ctl`'s exit code. The stage-chain, lifecycle, proof, resend, cross-node and index-crash tests now pass each side's lineage and stage block-minted IDs |
Mutations: the engine check removed, N-1 starts and **8 of 8** new IDs equal A's acknowledged ones (the RL-B
reissue); the check where the superblock is created removed, the disagreeing-reads case starts with the supplied UUID; the all-zero refusal removed, S3 starts a primary; the `--control`, `--rejoin` empty-directory and `--rejoin` own-UUID checks each removed, `test_space_n1`
fails (the `--control` one only on its exit code and message: with the check gone, no control plane answers in the
test, so the start fails later, after creating the directory). P2, P3 and P7 are the existing pair, rejoin and
failover tests, now started primary first (P3's unchanged command line: `test_health`'s node 0 restarts with
`--rejoin` and no `--space-uuid`); P9 is the existing standalone restarts.

RL-B states that N1 now refuses at creation (`test_lease_authority` L1-F and role_loss T1, T11, T12: a directory of
one space on each of two authorities) are built as directories created before N1 would be (P8), through
`init_uuid_from_map`, so their handshakes are still refused for the authority, as on main, and not earlier for the
space.

Migration (section 8): every test, harness and bench script that started a new primary with a supplied UUID now starts
the primary first and gives its generated UUID to the standby: the C++ tests `test_replication`, `test_io_fence`,
`test_create_ids`, `test_afr_r33`, `test_lease_authority`, `test_cluster`, `test_xnode`; the Python pair helper in
`test_health.py` (and the four tests that import it), `test_async_failover`, `test_lease_witness`, `test_afr_r33.py`,
`test_baseline_ha`, `test_index_wire`, `test_port_auth_admin` (and `test_port_auth_client`, which uses its pair),
`test_startup_errors` (E5) and `test_cluster_shards` (K7, flag dropped); `bench/run_replication.sh` with
`snc_bench` (which now prints `space HEX` and loads only once its standby is linked), `run_promotion.py`,
`run_standby_reads.py`, `run_failover.py` (which now waits for READY before its first kill), `conventional/run_replication.py`;
`experiments/afr_r33_torn_group/standby_divergence.py`. Docs: `docs/REPLICATION.md`, `docs/CLUSTER.md`, the
`snc_server` usage comment.

Limits, stated:

- **`--space-uuid` with `--control` is refused whatever its value**, as section 4 says; section 11's N-3 names only a
  value that differs from the map.
- **With `--control`, `--rejoin` takes the map's space** and compares nothing in its own directory: on an empty
  directory with the peer unreachable it starts as a primary of the map's space, which N1 allows (the map is a
  source); the empty-directory rule below applies without `--control`.
- **`--rejoin` refuses a `--space-uuid` that differs from its own directory's space** (exit 2). Section 8 says only
  that rejoin compares against its own directory's UUID; a contradicting flag is refused rather than ignored.
- **A rejoin interrupted after it moved the directory aside** (the seed fails, or the process dies mid-seed) leaves
  an empty directory; a restart whose command line has no `--space-uuid` is then refused until one is added
  (FACT-RUN, QA). Nothing is written; the node is unavailable, not unsafe. `docs/REPLICATION.md` therefore says to
  keep `--space-uuid` on a supervised command line.
- **`init_uuid_from_map` is the caller's word.** The engine cannot tell where `init_uuid` came from (section 4); an
  Engine-API caller that sets the field bypasses N1. `snc_server` sets it only through `control::apply`.
- **`seed_from` without `standby`** fetches a seed into a new directory, which then carries the seed's space, before
  the start is refused as a legacy directory (FACT-RUN, QA); no route from it to minting was found (AD-2 refuses the
  next adoption). Seeding is unchanged by this design (section 3, E5).
- **The empty-directory `--rejoin` refusal comes from the engine** (exit 1, "not started"), after the peer is asked;
  nothing is written.
- **Recorded experiments not changed** start primaries with supplied UUIDs and are refused by this build:
  `experiments/afr_role_loss/offline_promotion_l1f.cpp` (kept as the before-state; its rebuild with generated UUIDs
  belongs with N-6), `experiments/afr_lease_reuse/repro.cpp`, `experiments/afr_r41_r45/` `f4_stray_connect.py`,
  `f6_misdirected_standby.py`, `f6b_standby_window.py` and `r42_delayed_hello.py`,
  `experiments/index_removal_durability/prototype_qa/` `scan.py` and `sync.py`, and
  `docs/afr-001-working-notes/exp_reviewer_b/expB_o1.py`. Their outputs record earlier builds.
- **`bench/run_failover.py` cases `kill`, `degraded` and `partition`** start their standby without a lease source
  and are refused ("a replicated node mints only from lease blocks"), before this slice as well (FACT-RUN:
  main's script, refused at the standby's own start, a check that precedes N1); unchanged here. `rearm` runs.
- N1's coverage assumes N3 (D7), built in slice 5.


N2 mutations: the call removed, the `lease_hi` term, the `next_lease` term, the WAL scan, the checkpoint scan (manifest not read), `>=` changed to `>` on the ID lease, the `lease_blocks` condition, and an always-refusing check: each fails `test_lease_authority n2`. The `!standby` and `!fresh` conditions are structural (the check sits inside the primary-only branch, and a new directory holds nothing). N2 limits, stated:

- **The role condition** ("role reads `primary` and is tracked") is not a separate check. A role `standby`, malformed or missing-and-tracked directory is refused before it by the L1-F gate when it has no verified authority. A legacy directory (untracked, no role file) adopted with `--adopt-role primary` keeps its own path (E9, section 3; "a legacy directory keeps its own path", N3): it adopts if it holds no block evidence, and is refused by N2 if it does. Reading the N2 text literally would refuse every legacy adoption under lease blocks.
- **The N3 dependency is narrower than section 4 says** [INF]: an E3b directory's standalone start commits `next_lease = 1 + n`, which AD-1 refuses at its later adoption. Without N3 what remains is that start combined with a lost superblock write, and the legacy path above.
- **A refused start can still write the `io_fence` marker** when the directory has none and `--io-fence-adopt` is given (that step precedes every admission check, AD-1 included); otherwise nothing is written.
- **The scan reads the checkpoint and every WAL segment still present** (from the oldest segment's first LSN), only on a start with no authority on record and no block on record (a founder's first adoption, N-11, or an unverified former standby, which L1-F refuses first). Damage there aborts as recovery would, earlier.
- **P6 as written is gone with AD-1**: a standalone primary's counter start is refused at adoption.

N3 mutations: the `lease_blocks` condition restored, the `!authority_established_()` term dropped (always refused), the `!legacy` term dropped, and each term of the role predicate (standby, malformed, tracked) dropped or the refusal skipped for one role without lease blocks: each fails `test_lease_authority`. A scan of N2 from the newest segment, or from the second, fails `n2`; since slice 6 the oldest-segment case alone fails it, with the block ID created in X's slot so it lands on X's stream (Duet: the create's stream followed its slot), 4 of 4 runs. Equivalent, not killed: `!recovery_.fresh` added to the gate (a new directory with role missing is never tracked). N3 limits, stated:

- **D7's cost, built as accepted**: a standalone primary whose role file is lost or damaged is refused on every start, and nothing but a hand-written role file brings it back (unsupported; `--adopt-role primary` refuses a tracked directory). The error names no way out, because there is none.
- **A directory with nothing in it but a role `standby` file** (a standby start whose seed fetch failed or that crashed after its role write and before its first superblock) is refused as a primary too, with or without lease blocks (FACT-RUN, QA; with lease blocks it was refused before this slice). It holds no records and a new primary would get a new space UUID, so the refusal protects nothing; removing the role file by hand (an empty directory) starts it. Recorded, not changed: the design has no exception for it.
- **Fallout** (QA, FACT-RUN): none of the 28 process tests (`tls_suite` label, run in plain mode) reaches the changed path; every pair or cluster harness passes a lease source. `experiments/afr_space_lineage/standalone_role_loss.cpp` recorded today's outcomes before N3 (engine at `fc2a6f4`) and now reports its "today: started" cases as refused, which is N3's predicted outcome; it is kept as the before-state.

N4 and N4b mutations, each failing `test_lease_authority n4`: the seal check removed; the stage's lineage comparison dropped; the stage's block-minted check dropped, reading only the first entry, only the last, or only the first and last, or `<=` at 2^32; the export's counter check off, or counting durable objects only; the export's lineage-0 check removed; an in-memory Engine's lineage not kept; `same_lineage` without the own-nonzero term; `SlotReport.authority` left unset, in `slot_report` or in the stage reply (with bounded units the reply is built by the shard's report walk, which QA found left it 0; fixed). Driver and verb mutations, each failing `test_lineage_move`: the field untagged; the list decoder sizing its vector from the count token before reading entries; the `OBJS` authority check removed; the REFUSED comparison removed; the own-nonzero term dropped from it (both groups at 0); an `E_LINEAGE` answer retried instead of aborting, at the copy-ahead stage, the seal and the final stage (the driver never ends); SEAL sent the source's authority; the copy-ahead or final STAGE sent the destination's. Not killed, unreachable through `snc_server`: the abort on a copy-ahead or final **export** refused `E_LINEAGE`. A source refuses an export for lineage 0 (every `--control` node holds the cluster's authority) or a counter-minted ID in the slot (none on a supported path, section 4); its abort is the same one-line rule as the tested ones. N4 and N4b limits, stated:

- **Departures from section 4's wording.** `HAVE` does not carry the authority: the driver reads both groups' authorities from their primaries' `MOVE ROLE` answers before any request that writes, which covers the empty-slot seal the section names. The export answer (`OBJS`) carries the exporting node's, and the driver aborts the move when it differs from the source's `ROLE` answer, so objects from another node answering that port are never forwarded under the authority `ROLE` gave (Codex, #475). `INFO`, `SEAL` and `STAGE` reports carry it too. In requests the field is tagged (`authority=HEX`), so a request in the earlier layout is malformed rather than read with its fields shifted (Codex, #475). The node's refusal is a new `Status`, `E_LINEAGE`, appended at the end of the enum; only admin move answers and Engine move calls return it, never a client operation. The driver's refusal before `PREPARED` is a new driver result, `REFUSED lineage: ...`, and `snc_ctl` exits 1 for it.
- **N4b at the source checks every live object of the slot, durable or not, at every export**, so a counter-minted object is refused before any copy ahead (section 4's stronger option). A counter-minted object created during a copy ahead needs a counter-mode node, which takes part in no move (its lineage is 0), so that case is not reachable on a node that passes N4.
- **Re-seals at a start barrier are not checked.** A start barrier or promotion re-seals a slot whose move from this group is PREPARED, SEALED or STAGED, without a peer authority (the move record holds none). A cross-lineage move can reach PREPARED only through the Engine API or a driver from before this slice; the destination's stage check still refuses every object, and the slot stays sealed until the move is aborted (availability, not identity). Found by QA, not run.
- **`seal_slot` does not apply N4b.** A slot holding a counter-minted ID can be sealed; its final export is refused. Through the driver the copy-ahead export refuses first, so this needs the Engine API.
- **The driver needs both groups' primaries before PREPARED**: with one unreachable it waits until its deadline (STUCK), where it used to record PREPARED first.
- **A slot holding a counter-minted ID** passes the driver's comparison, is PREPARED, and is aborted at its first export, on every attempt.
- **A forged peer authority is a crafted request** (section 4, "What it does not cover"): the admin port's authentication (port authentication S2) decides who may send one.
- **Recorded experiments not changed**: `experiments/afr_space_lineage/cross_lineage_move.cpp`, `pre_adoption_move.cpp` and `experiments/index_removal_durability/prototype_qa/test_qa36a.cpp` call the old `seal_slot`/`stage_slot` signatures and no longer build against this engine; their outputs record earlier builds.
- **Upgrade the driver with the nodes.** An old driver against new nodes sends SEAL and STAGE without the tagged field and gets `NO bad request`, with objects in the request or without (FACT-RUN, `test_lineage_move` verbs; a list's count is read as a whole decimal token and its entries one by one, so a malformed line allocates nothing for its count): it retries until its deadline and leaves the move recorded (fail closed, no object written); `snc_ctl move --abort` from a new driver clears it. An old driver also cannot parse a new node's `OBJS`. A new driver against old nodes reads no authority from `MOVE ROLE` (0) and refuses the move before `PREPARED`. [INF, from the code; not run.]
