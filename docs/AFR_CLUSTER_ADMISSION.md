# Cluster admission of independently founded directories (design)

Status: **ACCEPTED by the owner as design** on 2026-12-17 (cody, "Yes.", `docs/handoff/AD_Owner_Decision.md`); rev 4, after Codex HOLDs at `4982b9c` and `94afe13` and Fable's F-1 at `7cbed36`. **Build go 2026-12-18 17:04:54 UTC** (cody: "Go."); slices 1 and 2 built: AD-0, AD-1, the counter-mode warning, AD-2 and AD-2a (section 10). Since lease blocks from first start (`docs/AFR_LEASE_BLOCKS_FIRST_START.md`, slice 2) no node mints from a counter: AD-0 and the warning are removed with counter mode, and AD-1 and AD-2 refuse old counter directories at every start. This answers the implementation prerequisite in Codex's final review of #284
(`docs/handoff/PR284_Codex_Final_Review.md`): "a fail-closed cluster-admission rule for independently founded
directories with potentially overlapping historical IDs, or ... a separate owner decision explicitly limiting the
supported configuration", deleted and checkpoint-reclaimed IDs included. **RL-B stays UNRESOLVED** and **AFR-G-01 stays PARTIAL**. F9 and the witness rollback limits are unchanged.

Labels follow `docs/ENGINEERING_PRINCIPLES.md`: FACT-SRC (read here, main `1668d95`), FACT-EXT (another project's
primary source), INF (inferred), HYP (not checked).

## 1. Summary

| Item | Answer |
|---|---|
| The hazard | A directory that ran as a standalone primary minted IDs from its own counter (leases 1, 2, ... below 2^32). Two such directories, founded independently, mint the same IDs. If both later sit behind one ID namespace (one multi-group cluster, or one group via a later move or join), an acknowledged ID, live or long deleted, can name the other directory's object. Live objects alone cannot rule it out: a deleted and reclaimed ID leaves no trace except the counter that issued it |
| Where a counter directory can enter a shared namespace | Only by taking a lease authority. Every multi-group node and every replicated node must mint from blocks of one named authority (`engine.cpp:729-731`, `:749-752`, FACT-SRC), and a directory with no authority on record takes one by **adoption** (E10 in `AFR_SPACE_LINEAGE.md` section 3; `engine.cpp:1206-1212` takes the block, `take_lease_block` `:2160-2178` checks only that the block lies above `max(lease_hi, next_lease)`) |
| Proposed rule (AD-0, AD-1, AD-2; rev 2) | **A directory that has ever started as a primary without lease blocks never starts with lease blocks, in any role.** On disk that is M: `lease_hi == 0` and `1 < next_lease <= 2^32`, whatever authority is on record. Any lease-block start with M is refused right after the superblock is read, before any write or witness call. AD-0 keeps a counter strictly below 2^32; AD-2 refuses a first-block start unless both superblock copies are valid (AD-2a: new directories write both) |
| Why it is fail-closed for deleted IDs | It reads the counter, not the objects. Every start as a counter primary commits `next_lease += n_shards` to the superblock before any shard can mint (`engine.cpp:1214-1217`), so `next_lease > 1` is durable before the first ID exists and never goes down; and with AD-0 a counter's `next_lease` always stays below 2^32. Today it does not quite: the start check refuses only `next_lease >= 2^32` (`:1202-1205`), so a counter within `n` of 2^32 mints at 2^32 and above (`:1213`, `:1395-1398`); `AFR_SPACE_LINEAGE.md` already records this as an implementation obligation (INF from FACT-SRC) |
| Format, wire, witness | No change. One check after the superblock read, one in `promote()`, the two counter bounds, one extra superblock write at creation, plus tests |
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

## 4. The rule (rev 2, after Codex's HOLD at `4982b9c`)

Counter history, on disk: **M = `lease_hi == 0` and `1 < next_lease <= 2^32`** in the superblock copy recovery reads.

**AD-0 (strict counter bound).** A counter start refuses unless `next_lease + n < 2^32`, and the post-replay bump
unless `max_seen + 1 + n < 2^32`, in checked arithmetic (no wrap). So a counter's `next_lease` is always below 2^32, and
every lease it hands out is below 2^32 too. Today the start check refuses only `next_lease >= 2^32`
(`engine.cpp:1202-1205`), so a counter within `n` of 2^32 mints at 2^32 and above (`:1213`, `:1395-1398`;
`AFR_SPACE_LINEAGE.md` section 4 obligation). The rev 1 bound allowed equality, which leaves `next_lease == 2^32` with
`lease_hi == 0` after counter IDs below it (Codex AD-B1); M now includes 2^32, which only a counter reaches: a standby
raises `next_lease` to `max_seen + 1` with `max_seen >= 2^32` (`:1724`), so to at least 2^32 + 1.

**AD-1 (counter history never meets an authority).** Every start with lease blocks refuses when M holds, whatever its
role and whatever authority is on record. The check runs right after the superblock is read (next to the AFR-R-38
listing check, `engine.cpp:1049-1050`). For a directory that has a superblock, nothing before that point writes: the
role entry, the authority-file removal, the seed and the step 7 commit all come later (`:1009-1018`, `:1205-1219`). This
covers every way in:

| Entry | Today | Under AD-1 |
|---|---|---|
| primary adoption (step 7, `:1206`) | takes a block | refused before the block request |
| `--standby` start of a counter directory (Codex AD-B2) | entry removes the authority file and writes role `standby`; a handshake can then verify an authority, a standby checkpoint raises `next_lease` past 2^32 (`:1724`) and erases M, and promotion (`:1554`) or an offline primary start takes a block | refused before the role write, so it never gets a handshake |
| online `promote()` | needs a verified authority (`:1548`), then takes a block | also checks M (defence in depth: a standby that passed AD-1 at entry cannot have M) |
| seed into a directory | only into a directory with no superblock and no data (`:1025-1029`) | unchanged: never lands on counter history |
| in-memory mode | returns before recovery (`:733-746`), persists nothing | unchanged |
| direct Engine API, static `--cluster` | the same `Engine::start` | the same check |

**AD-2 (both copies before a first block; rev 3).** A start that would take an existing directory's first block,
that is a primary start with blocks while `lease_hi == 0` (offline promotion included), a `--standby` start entering
the role while `lease_hi == 0`, or an online `promote()`, refuses unless **both** superblock slots hold valid copies. A
missing slot and an invalid slot are treated alike. (Slice 2 departure from rev 4, which listed the entering standby
start without `lease_hi == 0`: a surviving copy with `lease_hi != 0` holds a block, a counter start refuses
`lease_hi != 0` and no later commit clears it, so no counter run can sit behind it; refusing it, for example a deposed
block primary rejoining as a standby after a torn write, bought no safety. Section 10.)

Why both: Codex's AD-B3 counterexample (rev 1) and its rev 2 follow-up. A former empty standby holds a valid copy with
`next_lease == 1`; its first counter start writes the other slot and mints; if that newest copy is then damaged *or
removed*, recovery reads `next_lease == 1` and M is gone. Rev 2 refused only the damaged case; a removed slot looks like
a slot never written.

What makes a missing slot unambiguous: **AD-2a.** A new directory writes its initial superblock (generation 0, slot
`a`) before step 7 commits generation 1 (slot `b`). Rev 4 said only the step 7 commit is written at creation; that was
wrong: a fresh start also checkpoints before serving, which commits the second copy, so AD-2a only covers a process
that dies between the step 7 commit and that checkpoint, before any ID is acknowledged (section 10). That is one more
write of the existing format at creation, no new field. A seeded directory already has two slots after
its first start: the seed writes one (`seed.cpp:311-317`) and step 7 the other. So with AD-2a every directory that has
completed one start under an AD binary holds two valid copies, and a missing or invalid slot on an existing directory
means damage or removal.

Legitimate single-slot directories are only those an older binary created and started exactly once, with no checkpoint
since (any restart or checkpoint commits the other slot, `++generation`). Under AD-2 such a directory is refused at a
first-block start with a named error; starting it once in its current role (a standby restart, which is not a
first-block start) writes the second slot, and the first-block start then passes. An online `promote()` runs after
that start's own step 7 commit, so a running standby under an AD binary always has both slots. A standby that restarts
in its own role with one torn copy still recovers as today (AD-2 does not apply).

**What "its own role" means, and why a counter run cannot launder through it (rev 4, Fable F-1).** A `--standby`
start is exempt from AD-2 only when it is not an entering start: `entering = standby && role != STANDBY`
(`engine.cpp:1009`), and the role reads STANDBY only when the role file is exactly `standby\n` (`:197`). A missing,
damaged or `primary` role file makes the start an entering one, which AD-2 covers. `--adopt-role standby` applies only to
an untracked legacy directory; a tracked one is refused ("a recorded role is never overridden", `:988-993`).

Ordering, which this rests on: a counter start on a directory last in the standby role runs the start barrier
(`after_barrier`, `:1114`), and `recover()` writes role `primary` in `finish_barrier` (`:1413`, `:1515`; file and
directory fsync, `:201-212`) before `start()` sets `serving` (`:759`). So no ID is acknowledged while the role file
still says `standby`. A crash between the step 7 commit and the role write leaves role `standby` with a raised
`next_lease` but no acknowledged ID, so nothing is hidden there.

FACT-RUN (`experiments/afr_cluster_admission/`, engine unchanged): AD-T2 and AD-T2c directories with the role file as
left, removed, damaged, and removed plus `--adopt-role standby`. The role read `primary` at the first acknowledged
create in all 8 runs. Every `--standby` start was an entering start (AD-2 applies), and `--adopt-role standby` was
refused. Fable's proposed AD-3 (a post-replay ID check) is therefore not needed. The remaining way in is a role file
written `standby` by hand or restored separately from the superblocks (section 6).

Properties (INF from FACT-SRC, to be shown by section 7):

1. **Deleted and reclaimed IDs are covered.** M reads the counter, not the objects. `next_lease += n` is committed
   before any shard can mint (step 7 precedes `rt_->start()`), and nothing lowers it.
2. **Superblock loss.** Every copy written after a counter start shows M. A damaged or missing newest copy, whose
   surviving copy predates the counter, is refused by AD-2. No superblock and WAL or checkpoint data: refused already
   (`:1037-1043`). No superblock and no data: a new directory; IDs some lost directory once minted at that path are
   outside any check (as deleting the directory is). "No storage data" is not "no IDs were ever minted".
3. **Admission refusals are write-free, with zero witness calls.** AD-1 and AD-2 refuse right after the superblock
   read (and at the top of `promote()`), before the role write, the authority-file removal, the superblock commit and
   the block request. AD-0's post-replay bound is different: it fails after recovery has already committed the step 7
   superblock, so that refusal is fail-closed but not byte-identical.
4. **False positives are fail-closed.** A counter primary that started once and created nothing is refused too.

**Why the record is not part of M.** Rev 0 also required `lease_authority == 0`. A fresh standby whose handshake wrote
the verified file, restarted with no `--standby` and no lease source, starts as a counter primary (the former-standby
gate ran only with lease blocks before N3, slice 5 of the build), and every start copies the verified file's authority into the
superblock (`:1061-1066`). It then had the authority on record and counter history, and rev 0 let it adopt.

What it does not do: detect two authorities that share an ID (F9), copies of a block directory (E0), or a directory
whose superblock an old binary wrote back with record 0 after it held blocks (that one has `lease_hi != 0` and is
N2's case).

## 5. Alternatives considered

| Option | What it is | Why not recommended |
|---|---|---|
| B1. Owner decision limiting the supported configuration, no enforcement | document that counter directories must not adopt | not fail-closed; Codex asked for the rule or the decision, and the rule costs a few lines |
| B2. A superblock field `counter_hi` kept for life | lets a counter directory adopt for a single-group pair (keeping in-place standalone-to-HA upgrades) while refusing it in multi-group configurations | a persistent-format change (needs cody's yes). The field must survive seeding and promotion to every standby, and a single group with counter IDs can still be joined to others later only if every path rechecks it. Directories written before it carry 0 and are as unknown as A7. More surface for one upgrade path |
| B3. Scan the joining directory's live IDs | refuse if any ID is below 2^32 | misses deleted and reclaimed IDs (Codex); incomplete by construction |
| B4. A witness-side registry of admitted founders | the authority records the one counter founder it accepted | a witness-state change; still cannot see founders on other authorities; out of scope ("do not expand into a new coordination system") |

B4 costed (rev 4, Duet's note). What it would take: a new `founders` entry in the witnesses' Paxos state, one per
authority, recording the single counter founder (space UUID and counter high-water mark) allowed to adopt; a new witness
verb checked at adoption and at standby entry; carrying the entry through witness state upgrades and the F9 rules. What
it buys: one counter founder per authority may still upgrade in place (one standalone server to HA). What it does not
buy: two authorities each admitting their own founder, then joined by a slot move or a merged cluster, still alias, so
N4b and AD-1's refusal stay needed for every other founder. It is a witness state-format change (cody's call) for one
upgrade path, and the high-water mark it stores is the counter AD-1 already reads locally. Not recommended; it can be
added later without undoing AD-1.

## 6. Residuals

| Case | Status |
|---|---|
| A7: any adoption, standby entry or promotion of counter history by a binary without AD-1, at any date: before AD-1 ships, or after a rollback to an older binary (Codex AD-B3) | UNRESOLVED; undetectable on disk once a block is taken or a standby checkpoint raised `next_lease`. A best-effort scan for live IDs below 2^32 flags some; a clean scan proves nothing. Gating old binaries would need a format version bump (a format change, cody's call; not proposed). Recommendation: treat every directory that an older binary may have started with an authority as suspect, and re-create it |
| Existing directories with `lease_hi == 0` and `next_lease > 2^32` | a standby's checkpoint (normal) or a counter that crossed 2^32 before AD-0. Crossing needs about (2^32 - 1) / n counter starts (each reserves n leases), over 10^8 at n = 32; recorded as an owner-accepted residual if cody accepts AD, not claimed impossible |
| A rollback of a directory to an older copy of itself (backup restore, snapshot) | not detected today and not by AD-1: a restored copy can hide later counter starts. Unchanged limit, stated |
| Lost superblock write that leaves an older valid copy in its slot (storage that acknowledges an fsync it did not do) | outside the fault model (`AFR_001_DURABILITY_CONTRACT.md` FM-9: FLUSH and FUA must be honoured); AD-2 only catches a copy that is present and invalid |
| F9, copied directories, copied placement maps | unchanged (`AFR_SPACE_LINEAGE.md` section 7) |
| A standby directory from a binary that let standby restarts raise `next_lease` (the comment at `engine.cpp:1214` suggests one did), or a counter directory that entered the standby role before AD-1 and has not checkpointed since | AD-1 refuses its next start (fail-closed); it is reseeded instead |
| A role file written `standby` by hand, or restored separately from the superblocks, on a counter-run directory whose newest superblock copy is also lost | outside the fault model (a person editing or restoring metadata, the same class as editing a superblock); AD-2 then exempts the restart and M stays hidden. Stated, not closed |
| Hostile admin-port caller | unchanged (AFR-G-40, AFR-G-64) |

## 7. Tests for the implementation (none built)

| # | Case | Expect |
|---|---|---|
| AD-T1 | counter primary with creates, deletes and a checkpoint that reclaims them; restart with lease blocks as primary, as `--standby` (with a live block primary to hand-shake with), with `--adopt-role`, as a static `--cluster` member and through the Engine API | each refused; for every path the directory's bytes are unchanged and the lease callback and witness see zero calls |
| AD-T2 | former empty standby: one start, no checkpoint, so its slots hold generations 0 and 1 with `next_lease == 1` (recorded); restarted as a counter primary (generation 2, `next_lease == 1 + n`, recorded), acknowledged creates and deletes, killed before any checkpoint so no copy is rewritten; newest copy then damaged; restart with lease blocks as primary, as `--standby` and through the Engine API | refused by AD-2 on each path: bytes unchanged, zero lease calls; on rev 1 rules, admitted (the AD-B3 counterexample) |
| AD-T2c | AD-T2 with the newest copy removed instead of damaged | refused by AD-2 |
| AD-T2d | positive controls: fresh primary with blocks, its restart; fresh standby (handshake) and seeded standby, each promoted online and offline after one start; both slots valid and current | each starts; after the first start both slots are valid (AD-2a) |
| AD-T2f | AD-T2 and AD-T2c, each with the role file as left, removed, damaged, and removed plus `--adopt-role standby`: a `--standby` start, then online `promote()` where that start succeeds, then an offline primary start | every path refused, bytes unchanged, zero lease calls |
| AD-T2g | the ordering itself: a counter start on a standby-role directory; at the first acknowledged create, the role file reads `primary` and is durable (checked from a child killed at that point) | as stated |
| AD-T2e | single-slot directory as an older binary leaves it (hand-made: remove slot `a` after one start), offline promotion | refused with the named error; one restart in its own role, then the promotion passes |
| AD-T2b | a block standby with one torn copy, restarted in its own role | starts (AD-2 does not apply) |
| AD-T3 | counter primary started once, no creates | refused |
| AD-T4 | fresh directory started with blocks from the first start; restart | starts |
| AD-T5 | standby seeded from a block primary, checkpointed, then promoted offline and in place | starts (`next_lease >= 2^32`) |
| AD-T6 | two counter directories as groups of one static multi-group cluster (A2) | both refused; on the unfixed code, a reproducer showing the alias (an acknowledged ID of one group answered by the other) |
| AD-T5b | fresh standby, handshake with a block primary (verified file written), no records; restarted without `--standby` and without leases, creates; restarted with leases | refused (the case that broke the draft) |
| AD-T5c | AD-0 boundaries with a debug hook: counter start at `next_lease = 2^32 - n - 1` (last permitted, starts), `2^32 - n` (equality, refused), `2^32 - 1` (crossing, refused); post-replay bump at the same three points; restart after each; a hand-made superblock with `lease_hi == 0` and `next_lease == 2^32` started with blocks | as stated; the last is refused by AD-1 |
| AD-T5d | Codex's AD-B2 path on the unfixed code: counter directory with zero creates, `--standby` under a block primary, handshake, standby checkpoint, then online `promote()` and, separately, an offline primary start | admitted on the unfixed code (reproducer), refused at the `--standby` start with AD-1 |
| AD-T7 | mutations: drop the `next_lease > 1` term (AD-T1, AD-T6 fail); `<= 2^32` changed to `< 2^32` (AD-T5c fails); upper bound dropped (AD-T5 fails); check only at step 7 (AD-T1 standby path, AD-T5d fail); AD-2 dropped (AD-T2 fails); AD-2 accepting a missing slot (AD-T2c fails); AD-2a dropped (AD-T2d fails); AD-2 exempting a MISSING or MALFORMED role (AD-T2f fails); the role write moved after `serving` (AD-T2g fails); AD-0 back to `>` (AD-T5c fails) | as stated |
| AD-T8 | existing suites that start counter directories with `--leases` later (bench and test harnesses) | listed and changed to create the directory with blocks from the start; none silently weakened |

## 8. Decision for cody

| # | Decision | What a yes changes | Recommendation |
|---|---|---|---|
| AD | Adopt AD-1. It narrows D2: adoption by a founder is allowed only if it never minted, so a directory founded as a standalone counter primary never joins a lease authority, a replicated pair or a cluster | standalone-to-HA upgrade in place is gone; data moves by re-creating objects (new IDs). Harnesses that start counter directories and add `--leases` later must create them with blocks | **Yes.** It is the only option here that is fail-closed for deleted IDs without a format change, and it matches how CockroachDB and MongoDB treat foreign data |

Reviewers' condition on that yes (Fable and Duet, F-2): ship a loud start-up warning in counter mode
(the directory can never join a lease authority later) in the same change as AD-1, and take lease blocks from first
start as the next design.

**OWNER 2026-12-17 11:22:49 UTC, cody: "Yes."** AD accepted as design with the condition above; lease blocks from
first start and the migration utility are planning directions only; the over-bound residual is accepted as stated
(`docs/handoff/AD_Owner_Decision.md`). No build, runtime default, format or protocol change is approved.

After AD and Codex's review, the remaining prerequisites for building N1-N4b are the AFR-R-45 window (a `--standby`
start that fails after its superblock commit still demotes a lone primary) and cody's go for the build.

## 9. Review record

| Rev | Reviewer | Finding | Disposition |
|---|---|---|---|
| 0 | Opus adversarial agent | a verified former standby restarted as a counter primary copies the authority into its superblock and adopts | the record left out of M (section 4) |
| 0 | same | counter history can cross 2^32 | AD-0 |
| 1 | Codex AD-B1 (HOLD, `4982b9c`) | AD-0 allowed `next_lease + n == 2^32`, leaving `next_lease == 2^32` outside M | AD-0 strict, M includes 2^32, AD-T5c boundaries; crossed histories a stated residual |
| 1 | Codex AD-B2 | check only in step 7; a counter directory could enter as a standby, hand-shake, checkpoint past 2^32 and promote | AD-1 at every lease-block start, before any write; `promote()` checks too; AD-T1 every path, AD-T5d reproducer |
| 1 | Codex AD-B3 | property 2 assumed no older pre-counter copy; old binaries and rollback | AD-2; property 2 rewritten; residual rows for old binaries, rollback, lost writes; AD-T2, AD-T2b |
| 2 | Codex (HOLD, `94afe13`) | AD-2 missed a removed (not damaged) newest copy; property 3 overclaimed for AD-0's post-replay refusal | AD-2 needs both slots valid, AD-2a makes a missing slot unambiguous, single-slot dirs from older binaries handled; property 3 qualified; AD-T2 pins generations, AD-T2c, AD-T2d, AD-T2e |
| 3 | Fable F-1 (HOLD, `7cbed36`) | the own-role standby restart AD-2 exempts could launder an AD-T2/AD-T2c directory | not reachable: own role = role file exactly `standby`, written `primary` before serving (FACT-RUN, `experiments/afr_cluster_admission/`); definition and proof in section 4, AD-T2f, AD-T2g and mutations, hand-written role file a section 6 residual. Fable withdrew F-1 as blocking on this evidence |

## 10. Implementation

| Slice | What | Where | Tests |
|---|---|---|---|
| 1 | AD-0 at the counter start (before the step 7 commit) and at the post-replay bump (before its commit); AD-1 right after the superblock read on every start with lease blocks (primary, `--standby`, `--adopt-role`, cluster member) and first in `promote()`; a seed whose source minted from its own counter is refused before any seed file is written; the counter-mode start-up warning on every counter start | `src/core/engine.cpp` (`refuse_counter_history`, `kCounterSpent`), `src/core/seed.cpp` | `test_lease_authority admission`: AD-T1 (primary, `--standby`, legacy `--adopt-role primary` with zero `adopt_primary_check` calls), AD-T3 (2 shards and 1 shard), AD-T4, AD-T5 (bounds of M), AD-T5b, the seed case, AD-T5c (start and replay: last permitted, equality, crossing; a start with blocks after each refusal), AD-T6, the warning on a first start and a restart. Each AD-1 refusal: every file byte-identical, zero authority calls. `i3` now runs its block-to-counter checks on a directory with blocks from the first start (AD-T8) |
| 2 | AD-2 right after AD-1, for every start that would take an existing directory's first block, that is with `lease_hi == 0`: a `--standby` start entering the role, or a primary start with blocks; and in `promote()`. Both superblock copies must be valid, a missing copy counting as invalid; a fresh or just-seeded directory is exempt. AD-2a: a new directory writes the copy it is about to commit a second time, as generation 0, just before the step 7 commit | `src/core/engine.cpp` (`refuse_one_copy`), `src/core/storage.cpp` (`both_superblocks_valid`) | `test_lease_authority admission2`: AD-T2d (both copies while the first start is up: block primary, counter primary, standby, seeded standby; offline and online promotion), AD-T2 and AD-T2c with the role file left, removed and damaged, plus `--adopt-role standby` (AD-T2f), each refused untouched with zero authority calls, the hidden copy shown by `next_lease == 1`; AD-T2e and AD-T2b (one copy missing or torn: refused, one restart in its own role rewrites it, then the promotion passes); a deposed block primary with a torn older copy rejoining as a standby starts |

Mutations (each run against `test_lease_authority admission`): 14 of 15 caught, including the check placed at step 7,
just before step 7, for primaries only, M's bounds moved by one, AD-0 at `>` or after its superblock commit, the seed
check removed, and the warning on fresh directories only. Survivor: `lease_hi == 0` dropped from M, which changes no
reachable state (a directory with a block always has `next_lease > 2^32`).

Slice 2 mutations (`test_lease_authority admission2`): 7 of 9 caught (AD-2 dropped; a missing copy accepted; AD-2
for primaries only, for entering standbys only, or with a missing or damaged role exempt; the seeded exemption dropped;
the `lease_hi == 0` gate dropped for entering standbys).
Survivors: the `promote()` check (a running standby's own start already rewrote the other copy, so both are valid; defence
in depth, as in slice 1), and the AD-2a write. Section 4 says only the step 7 commit is written at creation; that was
wrong (FACT-SRC): a fresh start also checkpoints before serving (`engine.cpp`, the `recovery_.fresh` checkpoint in
`recover()`), which commits the second copy. So AD-2a only matters if the process dies between the step 7 commit and
that checkpoint, before any ID is acknowledged; without it, the next first-block start would be refused until one
restart in its own role. No test reaches that window.

Codex HOLD at `5688eac3`: recovery chose the copy in one pass and AD-2 counted valid copies in a second, so one failed
read of the newest copy during the first pass let AD-1 see the older copy and AD-2 then see two. Now
`read_superblock(dir, &both)` gives the chosen copy and the count from the same reads, and a copy that exists but
cannot be read (any error but `ENOENT`; an oversized file stays "invalid") refuses the start, for every start, not only
first-block ones. Tests: `debug_fail_superblock_read_once` on the newest copy of an AD-T2 directory, absent once and
`EIO` once, for an entering standby and an offline primary start: refused, files unchanged, zero authority calls. Both
mutants (two passes; read errors treated as absence) are caught.

Slice 2 reading and limits, stated:

- **`lease_hi == 0` gates both kinds of start.** Section 4 lists "a `--standby` start entering the role" without it.
  A directory whose surviving copy has `lease_hi != 0` is not taking its first block, and cannot hide counter history:
  a counter start refuses any directory with `lease_hi != 0`, and every later commit keeps it, so the lost copy had
  blocks too (FACT-SRC; QA reproduced the false refusal of a deposed block primary rejoining as a standby after a torn
  write, now a test).
- **Untracked legacy standbys with one copy are reseeded.** Section 4 says such a directory recovers by one start in
  its current role; for a directory with no role file and no `kSbRoleTracked`, every `--standby` start is an entering
  one, so AD-2 refuses it, and the message says to reseed it (FACT-RUN, QA).
- **The window section 4 relies on.** A counter start on a standby-role directory that dies before `finish_barrier`
  writes role `primary` leaves role `standby` with a raised `next_lease`. If its newest copy is then lost, a restart
  in its own role is admitted and rewrites both copies with `next_lease == 1`, and an offline promotion takes a block
  (FACT-RUN, QA). Nothing was acknowledged in that window (emits held, serving set after `recover()`), so no
  acknowledged ID can repeat; this is section 4's ordering argument, not a new gap.

Slice 1 limits, stated:

- **AD-1 reads the superblock copy recovery picks.** A damaged or removed newest copy could hide M (Codex AD-B3);
  slice 2's AD-2 closes it (AD-T2, AD-T2c).
- The `promote()` check is defence in depth: a running standby passed AD-1 at entry, and no test reaches it.
- `io_fence_start` runs before AD-1 and writes its marker into a directory with data and none only under
  `--io-fence-adopt`, so an AD-1 refusal on that start is not byte-identical for that one file.
- A seed from a counter source is refused after the new standby has created its directories and written its role
  file (as every refused seed is), so the directory is not untouched; no superblock, checkpoint, history or authority
  file is written (Duet N-2).
- `snc_server --control` resolves its node and placement (`control::resolve`, `tools/control.h`) before the engine
  starts: it writes `DIR/node` and `DIR/placement` and asks the control members, which are also the lease
  authority, so a counter directory refused there is not byte-identical and the control plane was contacted. This is
  so for every refused `--control` start; it is not an admission call, and A3 is refused regardless.
