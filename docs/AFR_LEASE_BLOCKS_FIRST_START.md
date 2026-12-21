# Lease blocks from first start: retiring the local-counter ID mode (design)

Status: **ACCEPTED** (LB-1 to LB-4, cody 2026-12-20 18:50 UTC, `docs/handoff/LEASE_BLOCKS_LB1_LB4_Owner_Decision.md`); build authorized as the slices in section 10. Design text rev 2 (2026-12-20; Codex HOLD and Duet FINDINGS at `6bccc16` applied, section 12). It follows the planning direction recorded with decision AD
(`docs/handoff/AD_Owner_Decision.md`: "Lease blocks from first start as production default: next design, planning
direction only") and the reviewers' condition on AD (Fable, Duet, F-2). It serves cody's rule: **an issued ObjectID never
names a different object.** AFR-G-01 stays PARTIAL; nothing here closes F9, restored-authority (AFR-R-19) or directory
rollback limits.

Labels follow `docs/ENGINEERING_PRINCIPLES.md`: FACT-SRC (read in source, main `3bfe5e2`), FACT-EXT (another project's
primary source), INF (inferred), HYP (not checked).

## 1. Summary

| Item | Answer |
|---|---|
| What changes | One ID mode. Every start that can mint (a primary start, with or without a data directory) takes its lease block from a lease authority. The counter path (leases 1, 2, ... below 2^32 from the directory's own superblock) is removed from the engine and from `snc_server` |
| A single node | Runs as an **authority of one**: one `snc_witness` process with no pair to watch (placement and leases only, an existing mode) and `snc_server --leases ... --lease-authority ID` pointing at it. No new authority code |
| Every node names its authority | Every minting start also names the authority's ID (`--lease-authority`, today required only on replicated and multi-group nodes). Without it, an in-memory node or a fresh directory accepts whatever authority answers, so a witness re-created after losing its state hands it blocks it already handed out (rev 1 review, section 12) |
| Why | Counter mode is the only way IDs are minted outside a lineage. AD-1 had to make such directories dead ends (never a pair, never a cluster); in-memory counter nodes repeat IDs on every restart (section 2.3). With blocks from birth, a single node can later gain a standby in place, and AD-0, the counter start, the post-replay counter bump and the counter warning go away |
| Existing counter directories | Refused at every start, as AD-1 already refuses them with lease blocks. Their objects move by re-creation through the client API (new IDs). No grandfather flag (decision LB-2) |
| Format, wire, witness | No change. Block start at 2^32 kept, so AD-1's test for counter history stays meaningful |
| Pin once | The ID is read once at founding and kept in the node's own configuration, never re-read from the witness at a start (LB-5); a launcher that re-reads it lets a re-created witness reissue to in-memory nodes and fresh directories (residual B-17) |
| Scope of the rule | ObjectIDs carry no space or authority field (`include/snc/object_id.h:1-3`), so two systems on two authorities mint the same IDs. The rule holds per authority lineage, as AFR-G-01's premise already states (one space, one lineage); two such systems never share a namespace (L1-D, L1-E, N4) |
| Availability cost | Every primary start (not only the first) needs a majority of its authority: this is already so for every block-mode node (`docs/AFR_LEASE_REUSE.md` 7.4). For a single node it is one co-located process. No hot-path cost: a block is taken only at start and promotion |
| Owner decisions | LB-1 adopt the rule (rec yes), LB-2 no grandfathering of counter directories (rec yes), LB-3 in-memory `snc_server` included (rec yes), LB-4 build (cody's go, after both reviewers) |

## 2. Facts today (main `3bfe5e2`)

### 2.1 Where counter mode lives

| Place | What it does | Source |
|---|---|---|
| `Engine::recover` step 7 | without `cfg_.lease_blocks`: refuses a directory that held blocks, refuses AD-0 (`next_lease + n >= 2^32`), prints the counter warning, then `lease_base = next_lease; next_lease += n` | FACT-SRC `src/core/engine.cpp:1266-1290` |
| post-replay bump | a replayed ID at or above `lease_base` moves the counter past it (AD-0 again); with blocks the same case is a refusal | FACT-SRC `engine.cpp:1480-1500` |
| AD-1, AD-2 | refuse counter history (M: `lease_hi == 0` and `1 < next_lease <= 2^32`) at any start with blocks, and a first block on one superblock copy | FACT-SRC `engine.cpp:278-284`, `:1110-1115`, `:1645-1650` |
| in-memory start | without blocks: no lease call at all; shards mint from `lease_base`, initialized to 1 for every engine | FACT-SRC `engine.cpp:771-787`, `:696` |
| where blocks are required today | multi-group clusters (`:770`), every replicated node (replica, standby, block seed source) (`:794-797`) | FACT-SRC |
| `snc_server` | sets `cfg.lease_blocks` only if `--leases`, `--witness` or `--control` is given; otherwise counter mode | FACT-SRC `tools/snc_server.cpp:853-865`, `tools/control.h:151-169`, `:298-301` |
| witness | `leases` machine, blocks from 2^32, identity chosen on first round, synced before the reply; serves with no pair to watch ("placement and leases only"), with one member when `--peers` is absent | FACT-SRC `tools/snc_witness.cpp:254-296`, `:886`, `:894` |
| take a block | refuses no block, a block below 2^32, an authority other than the named or recorded one, a block below what this directory used | FACT-SRC `engine.cpp:2329-2347` |
| Rust engine (research) | counter only (`next_lease` per open) | FACT-SRC `rust/src/shard.rs:97-176` |

### 2.2 Who depends on counter mode

| Dependent | Today | Evidence |
|---|---|---|
| A plain `snc_server --data-dir` with no lease flags | counter primary (prints the AD warning) | FACT-SRC |
| A plain `snc_server` with no `--data-dir` | in-memory counter node | FACT-SRC |
| Standbys | mint nothing; already need a named authority | FACT-SRC `:794` |
| `--control` clusters | already take blocks from first start (`control::apply`) | FACT-SRC `tools/control.h:298-301` |
| Engine-API tests | about 15 C++ test files build `Engine::Config` without `lease_blocks` (e.g. `test_crash`, `test_persistence`, `test_s1_admission` .. `test_s4_sync_tokens`, `test_u7`, `test_gauges`, `test_transfer`); `tests/harness.h:177-192` already has a stand-in authority (`test::lease_blocks`, disjoint blocks from 2^32, authority `0x7e57a07e`) | FACT-SRC (grep count; exact list is build slice 1's first step) |
| Python tests and benches that start `snc_server` with no lease source | candidates by grep: `tests/` b1_rehearse, b2_rehearse, test_baseline_retry, test_ckpt_cli, test_ckpt_failover, test_default_shards, test_gauges_admin, test_net_bench_rate, test_net_bench_verify, test_pilot, test_ready_order, test_s6, test_snc_recover_card, test_sync_readiness, test_system_objects; `bench/` b2_recover, b2_snc, pilot, run_net_matrix, s0_overhead, s6, tls_cost, durability/snc.py | FACT-SRC (heuristic grep; some may start a witness through a helper, to be confirmed) |
| Recorded experiments and frozen runs: CP-1A pilot and S6 (Profile A), Track B B1 and B2 SNC (Profile A via `bench/pilot.py`), the CI durability job (`bench/durability/snc.py`), counter-mode experiment reproducers under `experiments/` | counter mode | FACT-SRC; results stay valid for their recorded SHAs (they already pin engine identity); a rerun on a later main is a new run |
| Existing directories with counter history (M) | start only in counter mode (AD-1 refuses them with blocks) | FACT-SRC |
| Rust differential test in CI | starts `snc_server --data-dir` with no lease flag (`rust/tests/differential.rs:39-40`, run by `.github/workflows/rust.yml:43-46`); also `rust/bench.py` | FACT-SRC (rev 1 review) |
| Bench binaries | `bench/ckpt_walk_cost.cpp` builds `Engine::Config` without `lease_blocks`; `bench/snc_bench.cpp:376-380` sets blocks only with `--leases` | FACT-SRC (rev 1 review) |
| Seed sources | a block-minting seed source must name `--lease-authority` (`engine.cpp:795`); counter primaries are exempt today, so under LB every `--seed-port` primary names it (covered by LB-2 anyway) | FACT-SRC (rev 1 review) |
| Tests asserting counter behaviour | e.g. `tests/test_lease_authority.cpp:1734-1735` checks the counter warning; it goes with the warning | FACT-SRC (rev 1 review) |

### 2.3 What counter mode costs cody's rule today

- **In-memory restarts repeat IDs.** An in-memory node without blocks mints from lease 1 + shard on every start
  (`engine.cpp:696`, `:771-787`), so an ID acknowledged before a restart names a new, different object after it
  (FACT-SRC; INF that a client holding the old ID sees another object). `AFR_AUTHORITY_REFOUND.md` lists in-memory nodes
  as residual R4. With a block per start, the old ID answers "not found" instead.
- **Counter directories are dead ends.** AD-1 is fail-closed only because such a directory may never take a block.
- **Two ID modes, two sets of checks.** AD-0, AD-1, AD-2, the post-replay counter bump and the warning exist only
  because of counter mode.

## 3. Prior art: bootstrapping an ID or timestamp authority, and what a single node does

| System | Single node / first start | What SNC takes | Source |
|---|---|---|---|
| ZooKeeper | Standalone mode cannot grow: an ensemble "started with a single server ... will not be allowed to grow" while `standaloneEnabled` is true. With it false a single participant runs "the Distributed software stack" and can be grown by reconfiguration | a single node should be an ensemble of one, not a separate mode | FACT-EXT [ZooKeeper Dynamic Reconfiguration](https://zookeeper.apache.org/doc/r3.6.3/zookeeperReconfig.html) |
| etcd | a single-member cluster grows by `member add`, one member at a time; adding the second stalls the cluster until it joins (majority of two) | growing from one is a membership change with a quorum cost; out of scope here (section 7) | FACT-EXT [etcd runtime reconfiguration](https://etcd.io/docs/v3.6/op-guide/runtime-configuration/) |
| CockroachDB | `start-single-node` disables replication; scaling means restarting that node with `cockroach start --join` and adding nodes, then raising replication | the single node keeps its identity and data and becomes member one | FACT-EXT [cockroach start-single-node v24.1](https://docs.cockroachlabs.com/docs/v24.1/cockroach-start-single-node.md) |
| FoundationDB | redundancy mode `single` needs one machine, with one coordinator; "You can change the redundancy mode of a database at any time" | single is a configuration of the same cluster, not another kind of database | FACT-EXT [FoundationDB configuration](https://apple.github.io/foundationdb/configuration.html) |
| MongoDB | a standalone converts in place to a replica set (`replSetName`, `rs.initiate()`, `rs.add`). ObjectIds need no authority: timestamp, "a 5-byte random value generated once per client-side process", a counter "initialized to a random value" that "resets when a process restarts" | in-place growth is possible there only because IDs are probabilistic. SNC's rule is absolute, so random IDs are not taken (section 5, alternative B) | FACT-EXT [Convert a standalone to a replica set](https://www.mongodb.com/docs/manual/tutorial/convert-standalone-to-replica-set/), [ObjectId](https://www.mongodb.com/docs/manual/reference/method/objectid/) |
| Kafka (KIP-730) | producer IDs come in blocks of 1000 from the controller, committed to the metadata log before use; the broker keeps the block only in memory and takes a new one after a restart | SNC's lease blocks are this shape already; a block per start is normal there | FACT-EXT [KIP-730](https://cwiki.apache.org/confluence/spaces/KAFKA/pages/177049344/KIP-730+Producer+ID+generation+in+KRaft+mode) |
| TiDB PD (TSO) | the leader persists a window end to etcd before handing out timestamps in it; a new leader reads the stored end and starts above it; "if the PD Leader crashes, many pre-allocated timestamps would be wasted". Even a one-node TiDB runs PD | the authority persists before granting; gaps are cheap; nothing mints without it | FACT-EXT [PingCAP: time services](https://www.pingcap.com/blog/how-an-open-source-distributed-newsql-database-delivers-time-services/) |
| Twitter Snowflake | uniqueness rests on worker numbers handed out by ZooKeeper; a config override that duplicates one repeats IDs | an ID minted outside the coordinator cannot be proven distinct later | FACT-EXT, as cited in `docs/AFR_CLUSTER_ADMISSION.md` section 2 |

What SNC takes (INF): systems with a hard uniqueness rule (Kafka producer IDs, PD timestamps, Snowflake) never mint
without the authority, and accept gaps and an unavailable start as the price. Systems whose single node can grow
(ZooKeeper with `standaloneEnabled=false`, etcd, CockroachDB, FoundationDB) get there by making the single node a cluster
of one rather than a second mode. Not taken: random IDs (MongoDB), clock floors (rejected for AFR-R-19 in
`docs/AFR_WITNESS_RESTORE.md`), an embedded second authority implementation (section 5).

## 4. Design

**LB-1 (one ID mode).** A start that can mint takes a block from the lease authority, or does not start:

- `Engine::start` refuses a primary start, data directory or in-memory, when `cfg_.lease_blocks` is empty ("no lease
  authority: an SNC node mints only from lease blocks"). It is checked first, before the directory lock and before any
  write (next to the existing checks at `engine.cpp:770`).
- Removed: the counter branch of step 7, AD-0 (`kCounterSpent`) at start and at the post-replay bump, the counter
  warning, and the in-memory no-block path. The post-replay check keeps only its block-mode refusal.
- Kept: AD-1 and AD-2. They now refuse an existing counter directory at **every** start (every start has blocks), so
  old directories and directories written by an older binary stay fail-closed. `take_lease_block`'s checks, N1-N4b and
  the refound path are unchanged.
- A standby start is unchanged: it already needs a named authority and mints nothing until promotion takes a block.

**LB-2 (every node names its authority).** `Engine::start` also refuses a minting start with `cfg_.lease_authority
== 0`, and `snc_server` refuses at argument parsing (exit 2, no file written; placed after the existing refusals so their
messages do not change) a start without a lease source (`--leases`, `--witness` or `--control`) or without
`--lease-authority`. The ID comes from `snc_ctl --control HOST:PORT lease-authority` once the witness runs (an existing
command). Why it is needed (rev 1 review, BLOCKING): an in-memory start calls `take_lease_block` with an all-zero
superblock (`engine.cpp:778-782`), so with no named authority the identity checks (`:2336-2341`) and the floor
(`:2343`) test nothing; the same holds for a fresh directory. A witness that lost its state and was re-created with
`--new-state 1` starts again at 2^32 under a new random identity, and would hand such a node blocks already used.
Named, the new identity is refused. Today this optionality is harmless only because a directory pins the authority of
its first block; LB makes it the single rule.

**LB-3 (single node = authority of one).** The supported single-node deployment is two processes:

```
snc_witness --port 7400 --state /var/lib/snc/witness.state --new-state 1   # first start only; later starts omit it
snc_ctl --control 127.0.0.1:7400 lease-authority                        # prints the authority ID, once
snc_server  --data-dir /srv/snc-data --leases 127.0.0.1:7400 --lease-authority ID ...
```

The witness state should not live on the data directory's device (section 6, B-6). No new code; docs and the harness
helpers change.

Growing to a pair later (the upgrade AD-1 forbids for a counter directory), on today's code (INF from source, not
run; rev 2 after Codex's HOLD at `6bccc16`): `--leases` supplies blocks only, while `--witness` supplies blocks **and**
the witness list the readiness loop needs (`tools/snc_server.cpp:665-671`, `:858-862`; the loop at `:1927` runs only
with witnesses). A pair that keeps `--leases` never reports READY, so the witness never promotes. So: both members
restart with `--witness NAME@HOST:PORT` in place of `--leases` (same address, same `--lease-authority`), each with its
admin port; the primary adds `--replica-of`; the standby starts with `--standby` and the primary's space UUID; the
witness restarts with `--primary NAME@HOST:ADMIN --standby NAME@HOST:ADMIN` naming those admin ports. Off one host,
every process needs `--tls-dir` (without it every channel is loopback only, `tools/snc_witness.cpp:718-721`), and the
witness takes a one-entry `--peers NAME@ADDRESS:PORT` naming itself: without `--peers` it dials itself at
`127.0.0.1:port` (`:738-742`), and only the `--peers` branch checks that `--host` serves its own entry, so a TLS witness
with `--host <one address>` and no `--peers` would start and never reach its own quorum (INF, not run; tested
separately, LB-T4c). Whether a single node should start with `--witness` from day one (so growth changes no flag) is
left to the build: with no replica the readiness loop's behaviour for a lone primary is unchecked (HYP).

**LB-5 (pin once).** The authority's ID is read **once**, when the node is founded (`snc_ctl ... lease-authority`
against the new witness), and stored in the node's own configuration (its unit file, environment file or launcher
config), never in the witness's state and never re-read at a start. Why (Duet D-1, Codex item 2): the pin is only as
good as where the ID comes from. A launcher that runs `snc_ctl lease-authority` before every start passes a re-created
witness's new ID, and the node accepts it (Duet ran it at `3bfe5e2`). A data directory still has its superblock record
as a second pin (except a fresh one, B-16); an in-memory node has none, so it is back to today's repeat. The binary
cannot tell where its flag came from, so this is an operator rule, written into the procedure and every launcher and
harness helper the build ships, with the remainder stated as residual B-17. `take_lease_block` checks the configured ID
only after the grant (`engine.cpp:2329-2341`), so a refused start still consumes one block (a gap, as B-15; Duet D-2).

**LB-4 (tests).** Engine-API tests take `test::lease_blocks` and `test::kLeaseAuthority` from `tests/harness.h`
(present today). Tests that need an M directory (AD-1, AD-2 and N2 cases) make one by editing the superblock, as
`set_counter` (`tests/test_lease_authority.cpp:1577`) already does, not by running counter mode. Python tests and benches
start one witness through a shared helper.

## 5. Alternatives considered

| Option | What it is | Why not recommended |
|---|---|---|
| A. Embedded local authority | `snc_server` keeps a `leases` state file of its own when no authority is named | a second implementation of the authority (state format, sync, identity, refound) in the server; it shares the host either way, so it buys one fewer process and nothing else; growing it into a witness group needs the witness format anyway |
| B. Random lease per start (MongoDB, UUIDv4 style) | 56-bit random lease, no authority | probabilistic: about 2^28 starts give even odds of a repeat in one namespace (birthday bound). cody's rule is absolute |
| C. Clock-derived floor (F-4, TSO without a store) | lease from wall time | rejected for AFR-R-19 (Codex HOLD on #463): overlaps within one tick and under a clock behind |
| D. Keep counter mode for standalone only, blocks the default | today plus a flipped default | keeps two modes, AD-0 and the dead-end directories; the in-memory repeat stays |
| E. Grandfather existing counter directories (`--counter-legacy`) | old M directories keep starting in counter mode until migrated | keeps all the counter code alive for directories that, as far as we know, are all test or lab data (INF: no production deployment exists); decision LB-2 |

## 6. Trying to break it

| # | Attack | Result |
|---|---|---|
| B-1 | single witness's state lost, a new one started with `--new-state 1` | new random identity, blocks from 2^32 again. A node with a directory refuses it by its superblock record (`:2339`); an in-memory node or a fresh directory refuses it only because LB-2 names the authority (`:2336`), and only while the name is the one pinned at founding (LB-5). Fail-closed; the refused start consumes one block of the new witness (a gap, Duet D-2). Recovery is the refound procedure (`docs/AFR_AUTHORITY_REFOUND.md`), which works for one member (INF), but its inventory does not cover earlier in-memory runs (its R1/R4): an in-memory node's acknowledged IDs from before the loss stay a residual if the operator refounds |
| B-2 | witness state restored from an older copy, same identity | AFR-R-19, unchanged: a directory refuses a block below what it used (`:2343`); a node that never ran past the restore point, a second space on the same authority, and every in-memory node (it has no floor) can be reissued. Out of contract today (F-0); refound applies. Not made worse for directories; in-memory nodes gain this residual in place of today's certain repeat |
| B-3 | node crashes after the witness granted a block, before its superblock commit | the witness is ahead; the next start takes a higher block; the gap is unused leases (as PD's wasted window). Safe |
| B-4 | in-memory node restarts | a fresh block each start from its named authority, so an old ID answers "not found", never another object, as long as the authority's state is neither lost-and-refounded nor restored (B-1, B-2) |
| B-5 | authority down, or slow, at a restart of a single node | the node does not start (fail-closed). This is the availability cost (section 8) |
| B-15 | `take_leases` times out and retries while the first request is still granted (`tools/control.h:151-167`, 4 s per ask) | two blocks granted for one start; only the returned one is used. Blocks are disjoint, so the cost is a gap, not a repeat (rev 1 review, confirmed) |
| B-17 | a launcher re-reads the ID from the witness at every start (against LB-5), and the witness was re-created | accepted: an in-memory node or a fresh directory takes blocks the old witness already granted, so IDs repeat (Duet ran it). An existing directory still refuses by its superblock record. Residual, as B-2; LB-T2b states it |
| B-16 | a data directory wiped and re-created after B-1 with the old `--lease-authority` | refused, as B-1. With the new ID (an operator copying it from the new witness): a new space on a new lineage; IDs of the wiped directory are gone with it (deleting a directory is outside every check, `AFR_CLUSTER_ADMISSION.md` property 2) |
| B-6 | witness state and data directory on one device, both rolled back together (VM snapshot, backup restore, dm-log-writes replay of one device) | a whole-node rollback: IDs acknowledged after the snapshot can be minted again for new objects. Same class as directory rollback, already out of contract (`AFR_CLUSTER_ADMISSION.md` section 6). Stated, not closed. With the witness state on another device, a data-only rollback loses the objects acknowledged after the snapshot (data loss, out of contract), but their IDs are not reissued: the witness is ahead, so every new block lies above every lease it ever granted (INF from the witness's synced `next`) |
| B-7 | two single nodes, each with its own witness, later merged into one cluster or slot moves between them | two authorities: refused by L1-D/L1-E and N4 as today. Founding two systems separately and merging them stays unsupported (as CockroachDB's refusal of a store from another cluster) |
| B-8 | two single nodes sharing one witness | disjoint blocks from one lineage; allowed and safe (INF from Paxos disjointness, `AFR_LEASE_REUSE.md` 7.4 premise A1) |
| B-9 | an Engine-API embedder supplies a fake `lease_blocks` (as the test stub does) | not preventable at the engine; the embedded API is outside the product contract. Stated |
| B-10 | a counter directory created by an older binary is started by a newer one | refused by AD-1 (and AD-2 for a hidden copy) with the AD-1 message. A rollback to an older binary can start it in counter mode again; harmless while it stays standalone, and AD-1 stays in the newer binary for when it comes back |
| B-11 | an older binary starts a block directory with no lease flags | refused today (`engine.cpp:1272`, "minted from lease blocks: it starts only with them"). Unchanged |
| B-12 | the CI durability job replays the data device after a crash and restarts the node | needs a witness whose state is not on the replayed device, else B-6 (the replayed superblock is behind the witness, which is fine; a replayed witness state behind the node is refused). The harness change must put it elsewhere |
| B-13 | a standby directory (never minted, `next_lease == 1`) restarted as a primary | needs blocks and N3's verification, as today |
| B-14 | `--new-state 1` passed on every witness start by a careless launcher | the witness refuses an existing state file (F9 guard, `docs/PAXOS_BALLOTS.md`); a deleted file is B-1 |

## 7. What stays open

| Item | Status |
|---|---|
| Growing a one-witness authority to three witnesses | **UNRESOLVED.** No witness membership change exists. An offline copy of the one state file to two new members is HYP safe (identical acceptor state, ballots distinct by member) and needs its own proof and tests; refound already installs one file on every member, which is the closest precedent. Not needed for this design: a single node can gain a standby with its one witness |
| A single witness is a single point of failure for starts and failover | stated; it is the single-node deployment's cost, as FoundationDB's one coordinator in `single` mode |
| ObjectID migration utility (old counter IDs to new block IDs) | planning direction only (AD decision); counter directories move by re-creation until it exists |
| Rust research engine | counter only; must take the same rule before any production Rust path (ADR-RUST-001). Not touched here |
| Whole-node rollback (B-6), F9, AFR-R-19 | unchanged |
| Start latency | one Paxos round at start; HYP small, to be measured in the build |
| A pin for in-memory nodes outside the operator's configuration | UNRESOLVED. An in-memory node has no disk, so LB-5 rests on the launcher; B-17 is the residual. A durable pin would need a file the node owns, which an in-memory node by definition does not keep (Duet D-1 (c)) |
| One-witness self-dial without `--peers` (section 4, LB-3) | INF from source, not run: a TLS witness with `--host <one address>` and no `--peers` never reaches its own quorum. The build should check it at start, as the `--peers` branch does, or the procedure uses a one-entry `--peers`; whether that works under TLS is UNRESOLVED |

## 8. Availability cost

FACT-SRC: block-mode nodes already take a fresh block at every primary start and promotion (`engine.cpp:1283-1288`,
`:1670`), so for them nothing changes. What changes is that a standalone node now has the same dependency: a primary
start (first or later) and an in-memory start need a majority of the authority (for one witness, that process).

What a block costs (FACT-SRC, rev 1 review): even with one member it is a full Paxos round over TCP to itself; each
broadcast waits at most 300 ms (`tools/paxos.h:274`, `:306`), the acceptor syncs its state before it replies, the
proposal gives up after 3 s (`tools/snc_witness.cpp:289`) and the node's `take_leases` after 5 s
(`tools/control.h:151-167`), or up to about 9 s when the witness hangs, since one ask waits up to 4 s (Duet, run: 8.2 s). So a witness whose state file sits on a busy device (for example the data device under a
checkpoint) can fail a start; and a supervisor must start the witness first, within those 5 s. INF: a co-located witness
fails with the host, so the extra failure modes are the witness process itself (crash, state damaged, slow sync),
handled by the same supervisor. No running node depends on the authority: each shard mints from one lease with a 64-bit
sequence for the whole run (`docs/AFR_LEASE_REUSE.md` 7.4 premise A4).

## 9. Tests for the build (proposed, none built)

| # | Case | Expect |
|---|---|---|
| LB-T1 | Engine primary start, data directory and in-memory, without `lease_blocks`, and with blocks but `lease_authority == 0` | refused before the lock and any write; directory byte-identical |
| LB-T2 | `snc_server --data-dir` and `snc_server` (in-memory) with no lease flag, and with one but no `--lease-authority` | exit 2, no file written; existing refusal messages unchanged |
| LB-T2b | in-memory node and fresh directory, witness re-created with `--new-state 1` (new identity): (i) the pin kept (LB-5) and (ii) the ID re-read from the new witness | (i) refused, zero IDs minted, one witness block consumed; (ii) accepted, and a repeat of an earlier run's IDs is possible: the stated residual B-17 |
| LB-T3 | in-memory `snc_server` with one witness: create, restart, read the old ID | not found; a new create's ID differs from every earlier one |
| LB-T4 | single node with one witness: creates, restart, creates; then the section 4 growth procedure with `--witness` on both members: standby catch-up, READY observed at the witness, the primary killed, the standby promoted by the witness, a pre-growth acknowledged object read back from the promoted node, then new creates; once on loopback and once with `--tls-dir` on two addresses and a one-entry named `--peers` | catch-up completes, READY is chosen, promotion happens, the pre-growth object survives, all IDs distinct |
| LB-T4b | negative control: the same growth with `--leases` kept on the pair | never READY; the witness never promotes (fail-closed, not a silent failover) |
| LB-T4c | TLS witness with no `--peers` and `--host <one address>` | records whether it never reaches its own quorum (the self-dial trap); the build either refuses this at start or documents it |
| LB-T5 | existing M directory (made by superblock edit), every start path | refused by AD-1, untouched, zero authority calls |
| LB-T6 | existing data directory with acknowledged objects; its single witness's state deleted and re-created; node restarted with the pinned ID | refused (authority mismatch); superblock, role and authority files byte-identical; the new witness's `next` advanced by one block (consumed, not used) |
| LB-T7 | durability job: crash and replay with the witness state off the replayed device | recovery passes, new block above every used lease |
| LB-T8 | mutations: allow a start without `lease_blocks` (LB-T1 fails); drop AD-1 (LB-T5 fails); the parse check removed (LB-T2 fails) | as stated |

## 10. Build slices (proposed)

1. **Tests and harnesses first, no behaviour change.** Every Engine-API test, Python test and bench that starts a
   minting node without a lease source gets one (`test::lease_blocks`, a one-witness helper). AD tests build M
   directories by superblock edit. Main stays green with counter mode still present, which proves nothing depends on it.
2. **Engine and server.** LB-1 and LB-2, removal of the counter code, LB-T1..LB-T6 and LB-T8; docs (README, CLUSTER,
   REPLICATION, `AFR_CLUSTER_ADMISSION.md` status) updated.
3. **Durability harness.** LB-T7 (the CI durability job and `bench/durability/snc.py`).

Frozen Profile A harnesses (`bench/pilot.py`, `bench/b2_snc.py`, `bench/s6.py`) keep their recorded results; their
identity guards already fail on any engine change, so a rerun is a new, separately authorized run.

## 11. Owner decisions for cody

| # | Decision | Recommendation |
|---|---|---|
| LB-1 | Adopt one ID mode: every minting start takes a lease block from an authority it names by ID (`--lease-authority`); counter mode is removed; a single node runs with one `snc_witness` | **Yes.** It makes every ID part of one lineage from birth, lets a single node gain a standby in place, and deletes code instead of adding it |
| LB-2 | Existing counter directories are refused at every start, with no grandfather flag; their data moves by re-creation | **Yes.** Inventory confirmed by cody on 2026-12-20 18:14 UTC (decision card in the design thread, option "No, all test or lab data"): no counter-mode data directory holds data he needs to keep. This confirms the inventory only; LB-2 itself is still his decision after both reviews |
| LB-3 | In-memory `snc_server` also needs an authority | **Yes.** Without it, a restart hands out the same IDs again (section 2.3) |
| LB-4 | Build the three slices | cody's go, only after Codex and Duet clear this design |

## 12. Review record

| Rev | Reviewer | Finding | Disposition |
|---|---|---|---|
| 1 | Opus adversarial reviewer (subagent, read-only, source reasoning) | BLOCKING: in-memory nodes and fresh directories have no pin and no floor, so a re-created or foreign witness reissues | LB-2: every minting start names its authority; B-1, B-2, B-4 rewritten; B-16; LB-T2b |
| 1 | same | growing to a pair was one line and missed the primary's flag, the witness restart, TLS and a self-dial trap | section 4 procedure; open item; LB-T4 with TLS |
| 1 | same | dependency list missed the Rust differential CI test, bench binaries, seed sources, the warning test | section 2.2 rows |
| 1 | same | availability understated (300 ms broadcasts, 3 s proposal, 5 s take, start order) | section 8 |
| 1 | same | IDs carry no space field: rule holds per lineage | section 1 row |
| 1 | same | confirmed: one-member witness works (majority 1), B-14, B-15, N2 reach, post-replay refusal suffices, harness stub across fork; FACT-SRC lines true with small offsets | offsets corrected |
| 1 (`6bccc16`) | Codex (HOLD, comment 7891888595) | growth recipe with `--leases` can never reach READY (`--witness` supplies both blocks and the witness list; readiness loop needs witnesses); TLS self peer; LB-T4 must prove catch-up, READY, promotion and survival, with a leases-only negative control | section 4 growth procedure rewritten with `--witness` on both members and a named one-entry `--peers`; LB-T4, LB-T4b, LB-T4c |
| 1 (`6bccc16`) | Codex, Duet D-1 (FINDINGS, Duet `7c7fcbd`, run) | pin once: a launcher re-reading the ID from a re-created witness defeats LB-2 for in-memory and fresh directories | LB-5; residual B-17; LB-T2b split (kept pin vs re-read); LB-T6 on an existing directory with records unchanged and the consumed block |
| 1 (`6bccc16`) | Duet D-2 | a refused start still consumes a block | B-1 and LB-5 say so |
| 1 (`6bccc16`) | Codex, Duet | confirm the counter-directory inventory with cody before re-creation | LB-2 recommendation made conditional on cody's confirmation |
