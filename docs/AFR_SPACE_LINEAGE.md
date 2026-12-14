# One lease lineage per space: detecting and refusing a second authority (design)

Status: **PROPOSED, revision 1**, docs only. The premise is ACCEPTED as contract direction (cody, 2026-12-14 05:29 UTC,
`docs/handoff/SPACE_LINEAGE_Owner_Decision.md`); nothing in this design is accepted or authorized until Codex reviews it
and cody says yes. No engine, witness, wire-protocol or persistent-format implementation is authorized. **RL-B stays
UNRESOLVED** and **AFR-G-01 stays PARTIAL**. The witness rollback limits and the F9 requirements
(`docs/PAXOS_BALLOTS.md` 6, 9) are unchanged.

Labels follow `docs/ENGINEERING_PRINCIPLES.md`: FACT-SRC (read in this repository on main `fc2a6f4`), FACT-RUN (run
here), FACT-EXT (read in another project's primary source), INF (inferred), HYP (not checked).

## 0. Summary

| Item | Answer |
|---|---|
| The problem | Two lease authorities whose counters overlap hand out the same lease blocks (both start at 2^32). If nodes of **one space** mint from both, an ObjectID of that space names two objects. RL-B reproduces it 8 of 8 (`docs/AFR_ROLE_LOSS_RECOVERY.md` 5); rerun on main `fc2a6f4` (R-RL-2 merged), `run.sh SRC BUILD impl`: same space 8 of 8, different space 8 of 8, control refused, all expected outcomes held [FACT-RUN, 2026-12-14] |
| Where it enters | Only where a space gets an authority without one being checked against the other: a space created twice (a supplied UUID at a new primary directory), and a directory that adopts an authority with no recorded one while holding block leases (pre-7.7 directories). Every other path already compares authorities (section 3) |
| Smallest design | **N1** a space UUID is generated once, at the creation of the space, and a directory that can mint never takes a supplied UUID at creation (outside the control-plane map, where the authority's own quorum generated and stores it). **N2** a directory with no recorded authority adopts one only if it never minted from blocks. No wire, witness-state or on-disk format change |
| What it cannot do | Detect two authorities that never communicate and share a space UUID, a copied or rolled-back authority state (F9), or a copied directory with no recorded authority. Detection needs coordination or a shared registry, which SNC does not have and this design does not add (point 5, section 6) |
| Decisions for cody | Five, section 10, one recommendation each |

## 1. The premise and what it is checked against

The premise (ACCEPTED): **one SNC space UUID belongs to exactly one authoritative lease-allocation lineage.** A lineage
is one lease authority (its permanent ID X, `docs/AFR_LEASE_REUSE.md` 7.7) together with its monotonic counter
history. One lineage may serve many spaces (every group of a `--control` cluster; several pairs on one lone
`--leases` authority); one space has exactly one lineage.

Why it is enough for AFR-G-01 [INF, from `AFR_LEASE_REUSE.md` 7.4 A1-A4]: within one lineage every block is disjoint
from every other (A1), so two mints under one lineage never collide whatever happens to local state. A collision
inside one space therefore needs two lineages for that space. AFR-G-01's wording is not changed.

## 2. Prior art: "same identity, independent bootstrap"

| System | How the identity is made | What is checked, where | Independent bootstrap with the same identity | Source |
|---|---|---|---|---|
| etcd | at bootstrap each member ID is SHA-1 of its peer URLs and the cluster token; the cluster ID is SHA-1 of the member IDs (no clock, no randomness for initial members) | peers reject a request whose cluster ID differs ("request cluster ID mismatch") | two clusters bootstrapped from the same configuration get the **same** cluster ID; etcd's answer is an operator rule: "it is highly recommended that each cluster is given a unique `initial-cluster-token`. By doing this, etcd can generate unique cluster IDs and member IDs for the clusters even if they otherwise have the exact same configuration" | FACT-EXT: `etcd-io/etcd` tag `v3.5.17`, `server/etcdserver/api/membership/cluster.go` `genID`, `member.go` `computeMemberId`; [clustering guide v3.5](https://etcd.io/docs/v3.5/op-guide/clustering/) |
| Kafka KRaft | a random `cluster.id`, written into each directory's `meta.properties` when it is formatted (KIP-1262: "the initial KRaft leader ... will randomly generate a cluster id as part of the bootstrap metadata write") | "If this ID doesn't match the KRaft leader's ID, the leader will reject requests from the node"; only when both sides have an ID | not detected; the KIP accepts that a deleted or changed `meta.properties` lets a node "join another cluster" and calls that "no worse than what exists currently" | FACT-EXT: [KIP-1262](https://cwiki.apache.org/confluence/display/KAFKA/KIP-1262:+Enable+auto-formatting+directories) (Accepted) |
| TiKV / PD | "When a new PD cluster is deployed, PD generates random cluster IDs"; "TiKV gets the cluster ID from PD and stores the cluster ID locally when it is initialized" | at each start TiKV compares its stored ID with PD's; on a mismatch "TiKV exits". The common cause: new PD, old TiKV data | not detected between two PD clusters that never meet | FACT-EXT: [TiDB cluster management FAQ](https://docs.pingcap.com/tidb/dev/manage-cluster-faq) |
| CockroachDB | `cockroach init` is a "one-time initialization of a new multi-node cluster" | a node whose stored cluster ID differs is refused (`AFR_LEASE_REUSE.md` 7.7, CockroachDB troubleshooting) | the one-time init is the only guard; nothing compares two clusters | FACT-EXT: [cockroach init](https://docs.cockroachlabs.com/docs/v24.3/cockroach-init) |
| Ceph | the operator generates the `fsid` once (`uuidgen`); "The `fsid` is a unique identifier for the cluster"; the monitor map is created with it | monitors and daemons carry the fsid (the OSD-side check was not read here, HYP) | uniqueness rests on the generator | FACT-EXT: [Ceph manual deployment](https://docs.ceph.com/en/reef/install/manual-deployment) |
| ZooKeeper | no cluster identity; zxids carry the leader's epoch | the epoch orders leaders inside one ensemble (`AFR_LEASE_REUSE.md` 7.2) | not addressed | FACT-EXT (as cited in 7.2) |

What SNC takes [INF]:

1. **Mint the identity exactly once, at one explicit bootstrap, by a generator, never by hand** (Kafka, TiKV, Ceph,
   CockroachDB's one-time init). etcd shows the failure when the identity is derived from configuration: identical
   configurations give identical identities.
2. **Store it on every member and check it at every contact** (all of them). SNC already does this for the authority
   ID (7.7-7.9) and the space UUID (superblock, `Hello`, seed).
3. **None of them detects two independent bootstraps that share an identity until they talk.** The ones that try
   (etcd's token) only make a collision unlikely. So SNC must not claim more (section 6).

Not taken: a cluster-wide registry service (no system above runs one across independent clusters, and SNC has none);
identities derived from configuration (etcd's failure mode).

## 3. Every entry path (point 2)

How a directory gets its space UUID and its authority today [FACT-SRC], and what changes.

| # | Path | Space UUID from | Authority bound by | Today, a second lineage for the space? | Proposed |
|---|---|---|---|---|---|
| E1 | new directory, primary, no UUID given | `random_uuid()` (`getrandom`, 128 bits; `engine.cpp:1038-1039`, `storage.cpp:273`) | the first block's ID, in the same first superblock write (`engine.cpp:1200`) | no (collision 2^-128 per pair, INF) | unchanged |
| E2 | new directory, primary, `--space-uuid` / `Config::init_uuid` | the operator (`snc_server.cpp:664`; documented: "a space can also start new on both sides (`--space-uuid`)", `docs/REPLICATION.md`) | its first block | **yes**: the same UUID on another authority starts a second lineage. This is how RL-B's group B got the shared space (the harness's fixed `kUuid`) | **N1: refused** |
| E3 | new directory, standby, `--space-uuid`, no seed | the operator | its configured ID, recorded at every start (7.8); verified only by an accepted `Hello` (7.9) | no: it mints nothing (A3) and is not promoted or started as a primary without the verified record, and a `Hello` must match space and authority (`replication.cpp:717`; 7.9) | unchanged (it is an assertion, checked by the handshake before anything is received) |
| E4 | `--control`: the group's space from the placement map | `snc_ctl init` (`random_uuid()` per group, `snc_ctl.cpp:194`), stored in the `placement` machine of the same quorum that runs `leases` (`control.h:260`) | the control quorum's blocks | no, unless a map is copied into another quorum (outside the supported histories, as F9) | unchanged; N1 keeps this as the one allowed supplied source |
| E5 | seed (`--seed-from`, reseed) | the source's superblock (`seed.cpp:291`) | `SNCSEED3`: both sides compare the authority ID; the source answers only with a verified authority (`seed.cpp:136-150`; 7.9) | no | unchanged |
| E6 | `--rejoin` | the peer's seed if the peer is primary (E5); else the node's own directory | as E5, or as its directory | only through E2: an **empty** directory with `--space-uuid` and no primary peer creates the space anew (`snc_server.cpp:925-970`) | N1 refuses that case (fail closed: it would serve an empty copy of the space) |
| E7 | promotion in place | unchanged directory | fresh block checked against configured and recorded ID (`engine.cpp` `take_lease_block`, `:2143`); verified record required (7.9) | no | unchanged |
| E8 | offline promotion (a standby's directory started as a primary) | unchanged | same as E7, plus the start gate for role `standby`/missing/malformed (`engine.cpp:1099-1105`, R-RL-2) | no | unchanged |
| E9 | legacy adoption, pre-role (`--adopt-role primary`) | unchanged | first block | no block IDs exist in such a directory (role files predate blocks, 7.9) | unchanged |
| E10 | adoption by a directory with **no recorded authority** (`lease_authority` 0: written before 7.7, or a standalone node given an authority) | unchanged | the first authority whose block passes the below-used check (`take_lease_block`; 7.7 migration rule) | **yes** when the directory already minted from blocks of another authority: a block above this directory's use can still overlap blocks that the old authority gave other members of the space (INF) | **N2: refused** if the directory ever minted from blocks; allowed otherwise (the space never had a lineage) |
| E11 | restored or copied directory (stopped primary's copy as a standby is documented, `docs/REPLICATION.md`) | the copy | its recorded authority | no while the record is set: any other authority is refused (7.7); with record 0 it is E10 | covered by the record and N2; a copy of a record-0, never-blocked directory remains (section 7) |
| E12 | authority replaced (fresh witnesses) | — | a new ID | no: every bound directory refuses it (7.7); a fresh directory with a supplied UUID was the way round it (E2) | N1 closes that way round (point 4, section 5) |
| E13 | old binary (before this change) | as E1/E2 | as today | E2 stays open on an old binary | migration rule (section 8) |
| E14 | in-memory node | no directory | blocks taken when configured (`engine.cpp:735-740`) | cannot replicate or be promoted (7.8) | unchanged |

Paths that already compare authorities and need nothing new: E3, E5, E7, E8, E9, E11 (record set), E14.

## 4. The design (points 1 and 3)

### N1. A space UUID is generated once

A directory that can mint (anything started without `--standby`) takes its space UUID at creation from exactly one of:

- the generator (`random_uuid()`), for the first directory of a new space outside `--control`;
- the control-plane placement map, under `--control` only: `snc_ctl init` generated it and the placement machine on
  the same witness quorum that hands out the blocks stores it.

Every other source of a space UUID for a new directory is refused before anything is written: `--space-uuid`, an
Engine `init_uuid` that does not come from the map, `--rejoin` on an empty directory with no primary peer. A standby
may still be given `--space-uuid` (E3): that is an assertion, verified by the handshake before it receives anything,
and the standby can mint only after a verified promotion.

Consequence [INF]: in supported configurations, each space UUID is created by exactly one directory or one
`snc_ctl init`, and every other directory of the space got it from there (seed, map, verified handshake, a copy). So a
second lineage for a space needs either (a) a 128-bit collision, (b) a copy of a directory or of an authority's
state, or (c) an unsupported crafted request. None of these is a supported configuration.

### N2. Adoption only for a space that never had a lineage

A directory with no recorded authority (`lease_authority` 0) takes its first authority only if it never minted from
blocks: `lease_hi == 0`, `next_lease < 2^32`, and no ID at or above 2^32 in its WAL or checkpoint (the checks 7.6
already makes for a start without blocks). Otherwise the start or promotion is refused: such a directory held blocks
from an authority it did not record, and no local evidence can show that the authority now answering is that one.

### What "checked against authoritative metadata" means here (point 1)

- **Recorded durably:** the space UUID in the superblock, every manifest and WAL header, the seed and the `Hello`; the
  authority ID in the superblock (written in the space's first superblock write, with its first block), in
  `DIR/lease_authority` once a primary verified it (7.9), and, under `--control`, the space in the placement map of
  the same quorum.
- **Checked against the authority itself, not against configuration:** every block carries the authority's ID from
  its own Paxos state, and every start as primary and every promotion compares it with the directory's record
  (7.7). The configured `--lease-authority` is a second check, not the source.
- **What is not authoritative:** nothing outside a space records which authority it belongs to. Under `--control` the
  placement machine does (the same quorum); for pairs on `--witness` or `--leases`, the binding lives only on the
  space's own directories and in the bytes they exchange. N1 makes that sufficient by removing the supported ways to
  give one space UUID to two independently created directories.

### Fail-closed behaviour (point 3)

Every refusal happens before the superblock changes and before any block is used, as 7.7's checks do. Under supported
configurations (m = 2 default, the named weaker configurations, standalone nodes), with N1 and N2 a second authority
cannot issue overlapping ObjectIDs for one space [INF, the proof below]; the cases outside supported configurations
are listed in section 7, each unresolved.

Argument [INF]: suppose two mints in space S come from two lineages L1 ≠ L2. Each mint came from a block of its
directory's authority, checked against the directory's record (7.7). So S has directories with different records. A
directory's record is set once, from its own first block (E1), from a seed or handshake of a directory of S (E3, E5,
then E7/E8), or by adoption (E10). Seeds and handshakes copy the record unchanged and refuse another. So two records
for S need two directories of S that each set their record from their own first block or by adoption. Both of S's
founding directories were created by N1 sources: generation (once per space, by probability) or the map (one quorum
per space). Adoption by a directory that minted from blocks is refused (N2). What remains is two founding directories
of S: a collision, a copied map or directory, or a directory of S that never minted from blocks being adopted twice,
which requires a copy (one directory adopts once). Each is listed in section 7. ∎

## 5. Authority replacement (point 4)

[FACT-SRC] Today an authority cannot be replaced in place: a fresh witness set gets a new ID and every bound directory
refuses it (7.7); a witness member cannot be restored or recreated into a live quorum (`docs/PAXOS_BALLOTS.md` 9.3,
9.4; F9 not solved). Losing a minority of witnesses keeps the lineage (the majority holds ID and counter).

[FACT-SRC, INF] The one way round it was E2: new data directories under the new authority **with the old space UUID**,
which is exactly a silently new allocation history for the space. N1 removes it.

Proposed rule: **no authority replacement is supported.** A space whose authority lost its majority cannot start a
primary or promote (L1 already refuses without a block); its data stays on disk. Recovering it needs a separately
approved procedure that proves non-reuse. What such a proof would need, and why none is proposed now [INF]: the new
authority must continue the old lineage's ID with a counter above **every** lease any member of the lineage was ever
given. The surviving evidence is each surviving directory's `lease_hi` and the accepted values of surviving witness
minority members; a lost node's block appears in neither, and a minority acceptor may have missed the last chosen
value, so no floor computed from survivors is proven. A skip-ahead margin has no bound (rejected as L4 in
`AFR_LEASE_REUSE.md` 7.2). Recorded as an availability limitation (decision D4).

## 6. Independent initialization (point 5)

**Duplicate space UUIDs cannot be detected when two authority quorums have never communicated** [INF, and FACT-EXT
that no system in section 2 does it]. Each quorum knows only its own Paxos state; each directory knows only what it
was given. Detecting the duplicate would need either coordination between the quorums or a registry that every
authority consults before binding a space. SNC has neither, and this design does not add one: a registry is itself
an authority that must not be duplicated, so it moves the question without answering it.

So SNC does **not** claim detection. It claims prevention by construction for supported configurations (N1, N2): a
duplicate needs a collision, a copy, or a crafted request. Where two such deployments never exchange IDs, the
duplicate has no effect inside SNC (no data path crosses authorities: handshakes and seeds refuse another space or
authority, slots move only under `--control`, where one quorum serves every group; 7.7). Its effect is outside SNC,
on clients that mix IDs from both: section 9.

## 7. What stays unresolved

| Case | Why it is not closed | Status |
|---|---|---|
| A copied or rolled-back authority state (same ID, overlapping counter) | the ID names the lineage, not its counter state | F9 and witness-state durability stay mandatory; UNRESOLVED as before |
| A copy of a directory with no recorded authority that never minted from blocks, each copy adopting a different authority | one directory adopts once; two copies are two founders that nothing compares. Copies of a primary's directory already reuse IDs from their shared counter without any authority (E0, `AFR_LEASE_REUSE.md` 2) | outside the fault model; UNRESOLVED |
| A placement map copied into another quorum | the map is the authority's own state | as F9; UNRESOLVED |
| A crafted request (a hand-written `PLACEMENT INIT`, a hand-edited superblock or record file) | the operator acts outside every supported interface | unsupported; UNRESOLVED |
| A 128-bit random collision | probability only | accepted as negligible (INF) |
| Old binaries create E2 spaces | they do not know N1 | migration rule (section 8) |
| A directory copied while bound, started as a second primary on the right authority | IDs stay distinct (fresh disjoint blocks); the data diverges | R2′'s concern, not AFR-G-01 |
| An authority that lost its majority | no proof of a floor (section 5) | availability limitation (D4) |
| A lone primary that never met a standby, after role loss | unchanged (AFR-R-35) | ACCEPTED LIMITATION, unchanged |

## 8. Migration implications

- **No format change.** N1 and N2 add refusals only: no superblock, WAL, record-file, witness-state or wire change.
- **Existing spaces are unchanged.** Their UUIDs stay. Spaces already created with a supplied UUID keep working; N1
  applies only to new directories. A deployment that may have used `--space-uuid` on two primaries of different
  authorities cannot be found by SNC (section 6): the operator lists each space's UUID (`HEALTH`, `uuid=`) and
  authority (`snc_ctl ... lease-authority`) once and checks for duplicates by hand.
- **Directories from before 7.7 that hold block leases** (record 0, `lease_hi != 0` or `next_lease >= 2^32`) are
  refused by N2: they are reseeded from a verified peer. If no member of such a space has a record, the space cannot
  start (D2). These exist only in lab and test environments (INF: 7.7 merged 2026-12-13).
- **Scripts and tests that start a new primary with `--space-uuid` or `init_uuid`** change: start the primary first,
  read the UUID it prints (or `space_uuid()`), give it to the standby, or seed the standby. Found by `grep` [FACT-SRC]:
  `tests/test_async_failover.py`, `test_lease_witness.py`, `test_afr_r33.py`, `test_health.py`,
  `test_baseline_ha.py`, `test_cluster_shards.py`, `test_index_wire.py`, `test_startup_errors.py`,
  `test_profile_check.py`; `bench/run_promotion.py`, `run_replication.sh`, `run_standby_reads.py`, `run_failover.py`,
  `profile_check.py`, `conventional/run_replication.py`, `snc_bench.cpp`;
  `experiments/afr_r33_torn_group/standby_divergence.py`; and the C++ tests that set `init_uuid` on primaries
  (`test_replication`, `test_afr_r33`, `test_create_ids`, `test_lease_authority`, `test_cluster`, `test_xnode`).
  Some of these start the standby with the same flag; those keep it. Recorded results are not rerun or changed.
- **Mixed versions:** an old binary does not enforce N1 or N2. Upgrade every node before creating a new space; never
  create a space with an old binary afterwards.
- **Rust engine:** standalone only, no authority (`rust/README.md`); N1 applies when it gains replication.

## 9. Namespace boundary (point 6)

AFR-G-01 guarantees uniqueness within a space; different spaces may hold identical ObjectID bytes. RL-B's
different-space variant shows it: two independent deployments issued the same 8 IDs bitwise, each in its own space
(FACT-RUN, `docs/AFR_ROLE_LOSS_RECOVERY.md` 5). That is not a violation of AFR-G-01.

One finding [FACT-SRC] the external-identity rule has to account for: in a `--control` cluster each group is its own
space (`snc_ctl init` gives each group a random UUID), and a slot move carries objects from one group's space to
another's **with their ObjectIDs** (`docs/MIGRATION.md`). So an object's space UUID changes when its slot moves, and
uniqueness across the cluster's spaces comes from the one authority (A1; L1-C, L1-D), not from AFR-G-01's wording.
Consequences [INF]:

- Inside one lineage, an ObjectID alone is unambiguous (A1). This is stronger than AFR-G-01 and is what slot moves
  need. It holds today for `--control` clusters and multi-group static clusters (one named authority, 7.7).
- Where IDs from more than one deployment can meet (a client of several deployments, exports, logs, audit records),
  the external identity must carry a qualifier. For a single group (pair or standalone), that is the space UUID. For a
  multi-group cluster the space UUID is not stable across a slot move; the stable qualifier is the cluster
  (`cluster_id` of the placement), whose groups share one lineage (D3).
- Today the wire carries no such qualifier (create and lookup answers carry the ObjectID only, `include/snc/wire.h`);
  `net::ClusterClient` talks to one cluster. No code change is proposed; the rule applies to clients and external
  records.

## 10. Decisions for cody (one recommendation each)

| # | Decision | Recommendation |
|---|---|---|
| D1 | Adopt N1: a space UUID is generated once; a new directory that can mint never takes a supplied UUID (only the generator, or the `--control` map). `--space-uuid` stays valid for standbys | **Yes.** It closes E2, E6 and the E12 way round with refusals only, no format change |
| D2 | Adopt N2: a directory with no recorded authority adopts one only if it never minted from blocks; otherwise refused (reseed) | **Yes.** Its cost falls on pre-7.7 lab directories only |
| D3 | External identity qualifier: the space UUID for a single group; the cluster ID for a multi-group cluster (its objects move between group spaces), stated as a rule for clients and external records, no wire change | **Yes** |
| D4 | No authority replacement is supported; a space whose authority lost its majority stays unable to mint until a separately approved, proof-carrying recovery exists; none is proposed | **Yes**, recorded as an availability limitation |
| D5 | RL-B classification, after Codex's review of this design: the same-space variant is closed for supported configurations by N1 and N2 once implemented and tested; the different-space variant is not an AFR-G-01 violation (section 9); residuals as section 7 | **Yes**, and RL-B stays UNRESOLVED until the review and the implementation tests below pass |

Implementation of D1 and D2 would be one bounded C++ slice; it needs its own authorization after review.

## 11. Test requirements (for the implementation; none built)

Preserved, unchanged: `experiments/afr_role_loss/offline_promotion_l1f.cpp` and its recorded output (RL-B same space
and different space, 8 of 8 each), `test_lease_authority` (`identity`, `two_authorities`, `cluster`, `pair`,
`role_loss`), `test_lease_witness.py`.

Positive (must keep working):

- P1 a new primary without a supplied UUID creates a space; its first superblock records the block's authority.
- P2 a standby with `--space-uuid` and no seed handshakes with its primary, records the authority, and is promoted.
- P3 a seeded standby (E5), a reseed, a `--rejoin` with a primary peer.
- P4 a copy of a stopped primary's directory started as its standby.
- P5 `--control`: `snc_ctl init`, nodes create their directories with the map's space, a slot moves, IDs distinct.
- P6 a standalone node without authority (generated UUID) and, once, its adoption of an authority (N2 allows it).
- P7 restart, promotion, offline promotion, failback: unchanged results.
- P8 a directory created before this change with a supplied UUID still starts (N1 is creation-only).

Negative (must refuse before anything is written; each with a mutation that removes the check and makes it fail):

- N-1 **RL-B same space, at its root:** the reproducer's group B created on authority B with A's space UUID
  (`init_uuid`, and `snc_server --space-uuid`): refused at creation; the directory stays empty. With N1 removed, the
  same run reissues 8 of 8.
- N-2 `--rejoin` on an empty directory with no primary peer: refused.
- N-3 an Engine `init_uuid` for a new primary outside `--control`: refused; under `--control` with the map's UUID:
  allowed (P5).
- N-4 a record-0 directory that minted from blocks (each of `lease_hi != 0`, `next_lease >= 2^32`, a WAL ID at or
  above 2^32), offered a block by another authority above its use: refused (today it adopts). With N2 removed: the
  overlap case reissues.
- N-5 the 7.7 checks unchanged: another authority's block for a recorded directory, at start and at promotion.
- N-6 RL-B different space: still 8 of 8 bitwise-equal IDs in different spaces, asserted as allowed, with every
  cross-space handshake and seed refused.

## 12. Review

Section to be filled by the adversarial review (reviewers told to break the design) before the PR is opened.
