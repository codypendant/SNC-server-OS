# Cluster admission of independently founded directories (design)

Status: **PROPOSED**, docs only. This answers the implementation prerequisite in Codex's final review of #284
(`docs/handoff/PR284_Codex_Final_Review.md`): "a fail-closed cluster-admission rule for independently founded
directories with potentially overlapping historical IDs, or ... a separate owner decision explicitly limiting the
supported configuration", deleted and checkpoint-reclaimed IDs included. Nothing here is implemented or authorized.
**RL-B stays UNRESOLVED** and **AFR-G-01 stays PARTIAL**. F9 and the witness rollback limits are unchanged.

Labels follow `docs/ENGINEERING_PRINCIPLES.md`: FACT-SRC (read here, main `1668d95`), FACT-EXT (another project's
primary source), INF (inferred), HYP (not checked).

## 1. Summary

| Item | Answer |
|---|---|
| The hazard | A directory that ran as a standalone primary minted IDs from its own counter (leases 1, 2, ... below 2^32). Two such directories, founded independently, mint the same IDs. If both later sit behind one ID namespace (one multi-group cluster, or one group via a later move or join), an acknowledged ID, live or long deleted, can name the other directory's object. Live objects alone cannot rule it out: a deleted and reclaimed ID leaves no trace except the counter that issued it |
| Where a counter directory can enter a shared namespace | Only by taking a lease authority. Every multi-group node and every replicated node must mint from blocks of one named authority (`engine.cpp:729-731`, `:749-752`, FACT-SRC), and a directory with no authority on record takes one by **adoption** (E10 in `AFR_SPACE_LINEAGE.md` section 3; `engine.cpp:1206-1212` takes the block, `take_lease_block` `:2160-2178` checks only that the block lies above `max(lease_hi, next_lease)`) |
| Proposed rule (AD-1) | **A directory that has ever started as a primary without lease blocks never takes a lease authority.** On disk that is: `lease_hi == 0` and `1 < next_lease < 2^32`, whatever authority is on record. Such a start is refused **before** the block is requested and before anything is written. It rests on AD-0: a counter start, and the post-replay bump, refuse when the leases they would use reach 2^32 |
| Why it is fail-closed for deleted IDs | It reads the counter, not the objects. Every start as a counter primary commits `next_lease += n_shards` to the superblock before any shard can mint (`engine.cpp:1214-1217`), so `next_lease > 1` is durable before the first ID exists and never goes down; and with AD-0 counter history always stays below 2^32. Today it does not quite: the start check refuses only `next_lease >= 2^32` (`:1202-1205`), so a counter within `n` of 2^32 mints at 2^32 and above (`:1213`, `:1395-1398`); `AFR_SPACE_LINEAGE.md` already records this as an implementation obligation (INF from FACT-SRC) |
| Format, wire, witness | No change. A few lines in the adoption branch and the two counter checks, plus tests |
| What it costs | A standalone primary can never become a replicated pair or a cluster member in place. Moving its data onto an authority means re-creating the objects through the client API (new IDs). Directories that already adopted an authority after counter history (before this rule) cannot be told apart and stay a recorded residual |
| Decision for cody | **AD-1 narrows D2** (accepted 2026-12-14: "only a founder that never held a block adopts an authority by its own block"). Under AD-1 a founder adopts only if it never minted at all, which in practice means no adoption. Recommendation: **yes** |

## 2. Prior art: admitting a member that already holds data

| System | What a joining member may bring | Check | Source |
|---|---|---|---|
| MongoDB (sharding) | nothing: "The shard that you add to your sharded cluster must be empty." (4.2 `addShard`) | operator rule; no identity check | FACT-EXT: [`addShard` v4.2](https://mongodb.com/docs/v4.2/reference/command/addShard) |
| CockroachDB | a store keeps the cluster ID it was created under; a node whose store belongs to another cluster is refused at join ("node belongs to cluster ... but is attempting to connect to a gossip network for cluster ..."). The documented fix is a new store directory or deleting the old one | identity check at first contact; data from elsewhere is never merged | FACT-EXT: [Troubleshoot cluster setup v24.3](https://www.cockroachlabs.com/docs/v24.3/cluster-setup-troubleshooting) |
| Twitter Snowflake | IDs are unique because each generator holds a distinct worker number: "worker numbers are chosen at startup via zookeeper", "overridable via a config file". An override duplicating another worker's number repeats IDs | uniqueness rests on the coordinator handing out the generator identity, not on checking issued IDs | FACT-EXT: [Announcing Snowflake](https://blog.x.com/engineering/en_us/a/2010/announcing-snowflake) |
| etcd, Kafka KRaft, TiKV | see `AFR_SPACE_LINEAGE.md` section 2: identity stored at bootstrap and compared at each contact; none merges independently created data | identity check | as cited there |

What SNC takes (INF): no system above admits a member whose existing data was minted under another identity
authority. They require an empty member (MongoDB) or refuse a foreign one (CockroachDB, TiKV, Kafka). Snowflake
shows the same structure as SNC's lease authority: IDs are safe only while every generator's range comes from the one
coordinator, so an ID minted outside it can never be proven distinct afterwards. AD-1 is the CockroachDB answer in
SNC terms: a directory's history is fixed by how it was founded, and one founded outside an authority never joins one.

Not taken: scanning a joining member's IDs for collisions. Deleted IDs make any scan incomplete,
which is exactly Codex's objection.

## 3. Where the hazard enters today

FACT-SRC unless marked.

| Path | Today | Under AD-1 |
|---|---|---|
| A1. Standalone counter primary, later started with `--leases` (single group, e.g. to add a standby) | adopts the authority by its first block; its counter IDs stay, now under the authority's lineage. A second independently founded directory can do the same on the same authority | refused |
| A2. Two standalone directories started as the groups of one static multi-group `--cluster` | each adopts the one named authority (L1-C requires it, `engine.cpp:729`); both keep overlapping counter IDs inside one cluster (INF; the Engine-API version is FACT-RUN in `experiments/afr_space_lineage/pre_adoption_move.cpp` on PR #284) | refused for both |
| A3. A counter directory joining a `--control` cluster | on `snc_server` its space UUID must equal the group's in the placement map (`snc_server.cpp:1237`), generated by `snc_ctl init`; it differs unless the UUID was supplied, which N1 (D1) refuses | refused (defence in depth) |
| A4. Slot move of counter IDs into another group | N4b (D5): only block IDs move | unchanged |
| A5. A directory created with lease blocks from its first start | takes its first block in the first superblock commit; never minted from a counter | unchanged |
| A6. A standby's directory | mints nothing; its own restarts do not raise `next_lease` (`engine.cpp:1214`). Its checkpoint raises `next_lease` above every ID it received (`:1724`), and those come from a block primary, so `next_lease` is 1 or at least 2^32 and AD-1 does not apply | unchanged |
| A7. Directories that adopted after counter history before AD-1 exists | nothing on disk distinguishes them: `next_lease` now lies in the block range and the counter high-water mark is gone | residual (section 6) |

## 4. The rule

**AD-1.** At a start with lease blocks as a primary (the `else if (!standby_())` branch of step 7,
`engine.cpp:1206`), before `take_lease_block` is called: if the superblock has `lease_hi == 0` and
`1 < next_lease < 2^32`, the start is refused with a named error ("this
directory minted from its own counter and never takes a lease authority; re-create its objects on a new directory").

Properties (INF from FACT-SRC, to be shown by the tests in section 7):

1. **Covers deleted and reclaimed IDs.** The test is on the counter. The reservation `next_lease += n` is committed
   with the superblock before any shard can mint (step 7 precedes `rt_->start()`), and the counter only grows
   (checkpoints raise it to above every seen ID, `:1724`; nothing lowers it).
2. **Survives one lost superblock write.** Every superblock written after the first reservation carries
   `next_lease > 1`, so losing the newest copy leaves an older one that also shows it. If no copy survives and the
   directory holds WAL or checkpoint data, recovery already refuses it (`engine.cpp:1037-1043`); if it holds none,
   nothing was ever acknowledged from it.
3. **Refuses before any write.** It runs before the block request, so a refused start leaves no authority on record
   and takes no block (unlike adoption today, where the block is recorded before replay; `AFR_SPACE_LINEAGE.md` N2).
4. **False positives are fail-closed.** A counter primary that started once and never created an object is refused
   too (its reservation alone raises `next_lease`). It holds no objects, so a new directory loses nothing.

**AD-0 (prerequisite, from `AFR_SPACE_LINEAGE.md` section 4).** A counter start refuses when
`next_lease + n > 2^32`, and the post-replay bump when `max_seen + 1 + n > 2^32`. Without it a counter close to 2^32
mints into the block range, its `next_lease` passes 2^32 and AD-1 no longer sees it. Unreachable in practice (about
2^32 / n starts), but the rule's boundary rests on it.

**Why the record is not part of the test.** A draft also required `lease_authority == 0`. Review broke it: a fresh
standby whose handshake wrote the verified file, restarted with no `--standby` and no lease source, starts as a counter
primary (the former-standby gate runs only with lease blocks, `engine.cpp:1120`), and every start copies the verified
file's authority into the superblock (`:1061-1066`). It then has the authority on record, `lease_hi == 0` and counter
history, and the draft let it adopt. N3 (`AFR_SPACE_LINEAGE.md`) refuses only a start without a verified authority, so
it misses this too. Testing the counter alone covers it.

What it does not do: detect two authorities that share an ID (F9), copies of a block directory (E0), or a directory
whose superblock an old binary wrote back with record 0 after it held blocks (that one has `lease_hi != 0` and is
N2's case, refused there).

## 5. Alternatives considered

| Option | What it is | Why not recommended |
|---|---|---|
| B1. Owner decision limiting the supported configuration, no enforcement | document that counter directories must not adopt | not fail-closed; Codex asked for the rule or the decision, and the rule costs a few lines |
| B2. A superblock field `counter_hi` kept for life | lets a counter directory adopt for a single-group pair (keeping in-place standalone-to-HA upgrades) while refusing it in multi-group configurations | a persistent-format change (needs cody's yes). The field must survive seeding and promotion to every standby, and a single group with counter IDs can still be joined to others later only if every path rechecks it. Directories written before it carry 0 and are as unknown as A7. More surface for one upgrade path |
| B3. Scan the joining directory's live IDs | refuse if any ID is below 2^32 | misses deleted and reclaimed IDs (Codex); incomplete by construction |
| B4. A witness-side registry of admitted founders | the authority records the one counter founder it accepted | a witness-state change; still cannot see founders on other authorities; out of scope ("do not expand into a new coordination system") |

## 6. Residuals

| Case | Status |
|---|---|
| A7: directories that adopted after counter history before AD-1 is built (lab and bench directories from before #269, 2026-12-13) | UNRESOLVED; undetectable on disk. Audit at upgrade: a best-effort scan for live IDs below 2^32 flags some; a clean scan proves nothing. Recommendation: treat every directory created before #269 that now holds an authority as suspect and re-create it |
| F9, copied directories, copied placement maps | unchanged (`AFR_SPACE_LINEAGE.md` section 7) |
| A standby directory from a binary that let standby restarts raise `next_lease` (the comment at `engine.cpp:1214` suggests one did): `lease_hi == 0`, `1 < next_lease < 2^32`, no counter IDs | HYP, not checked in history. AD-1 refuses its offline promotion (fail-closed); it is reseeded instead |
| Hostile admin-port caller | unchanged (AFR-G-40, AFR-G-64) |

## 7. Tests for the implementation (none built)

| # | Case | Expect |
|---|---|---|
| AD-T1 | counter primary with creates, deletes and a checkpoint that reclaims them; restart with lease blocks | refused before any block is requested (witness sees no `TAKE`); superblock, role and verified file byte-identical |
| AD-T2 | AD-T1 with the newest superblock copy damaged | refused |
| AD-T3 | counter primary started once, no creates | refused |
| AD-T4 | fresh directory started with blocks from the first start; restart | starts |
| AD-T5 | standby seeded from a block primary, checkpointed, then promoted offline and in place | starts (`next_lease >= 2^32`) |
| AD-T6 | two counter directories as groups of one static multi-group cluster (A2) | both refused; on the unfixed code, a reproducer showing the alias (an acknowledged ID of one group answered by the other) |
| AD-T5b | fresh standby, handshake with a block primary (verified file written), no records; restarted without `--standby` and without leases, creates; restarted with leases | refused (the case that broke the draft) |
| AD-T5c | counter `next_lease` set to `2^32 - n + 1` (debug hook); counter start | refused by AD-0 |
| AD-T7 | mutations: drop the `next_lease > 1` term (AD-T1, AD-T6 fail); drop the `< 2^32` term (AD-T5 fails) | as stated |
| AD-T8 | existing suites that start counter directories with `--leases` later (bench and test harnesses) | listed and changed to create the directory with blocks from the start; none silently weakened |

## 8. Decision for cody

| # | Decision | What a yes changes | Recommendation |
|---|---|---|---|
| AD | Adopt AD-1. It narrows D2: adoption by a founder is allowed only if it never minted, so a directory founded as a standalone counter primary never joins a lease authority, a replicated pair or a cluster | standalone-to-HA upgrade in place is gone; data moves by re-creating objects (new IDs). Harnesses that start counter directories and add `--leases` later must create them with blocks | **Yes.** It is the only option here that is fail-closed for deleted IDs without a format change, and it matches how CockroachDB and MongoDB treat foreign data |

After AD and Codex's review, the remaining prerequisites for building N1-N4b are the AFR-R-45 window (a `--standby`
start that fails after its superblock commit still demotes a lone primary) and cody's go for the build.
