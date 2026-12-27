# Finishing the Rust engine: build plan

**Status: PROPOSED, 2026-12-27. Docs only. It authorizes no Rust code, no C++ change and no R640 run.** The build
starts after Codex and Duet have given their recommendations and cody has said go (section 8).

This is the one plan for the Rust engine. Once accepted, it replaces the build order, Stage C outline and per-slice
gates of [RUST_CXX_COMPARISON_PLAN.md](RUST_CXX_COMPARISON_PLAN.md). That document stays in force for how the two engines are
measured (its sections 5.4 and 6) and as the record of discrepancies up to 2026-12-12.

Labels: **FACT** = read in the code at `497cb7d3` or run; **INF** = inferred. All sizes and dates are INF.

## 1. The answer

**Why it feels further away (FACT).** Between 2026-12-10 and 2026-12-27, 75 commits on `main` touched the C++ engine
(`src`, `include`, `tools`) and 22 touched `rust/`. None added a Rust capability after the server slice of
2026-12-10; they were correctness fixes and tests. Rust has 2,336 lines against about 30,300 in C++. It serves one
shard, without checkpoints, sessions, an index, transfers, replication or TLS.

**What to do.** Make Rust the main line of work now. Freeze C++ except for confirmed data-loss and safety defects.
Build in five stages, with the same bytes on disk and on the wire as C++, so that C++ can check every stage. Give one
go per stage instead of one per slice.

**When.** There are three finish lines, counted from cody's go:

| Finish line | What it means | Slices | Elapsed (INF) |
|---|---|---|---|
| **F1** | Rust replaces C++ for a single node | about 18 | 1 to 2 weeks |
| **F2** | Rust replaces C++ for the reference setup: a synchronous pair with witnesses. **Rust becomes the default engine here** | about 30 | 2 to 4 weeks |
| **F3** | Clusters and slot moves; C++ becomes a frozen reference | about 36 | 3 to 6 weeks |

The basis and its weak points are in section 6. The dates hold only if the C++ freeze (RB-2) holds, because the two
engines share the same reviewers and the same merge taps. After Stage 1, the measured rate replaces this table.

## 2. What exists today

FACT, from reading the code. "Lines" is the approximate size of the C++ reference, given only to show scale: Rust is
written from the contracts, not translated.

| Capability | Rust today | Missing in Rust | C++ lines |
|---|---|---|---|
| Single-node engine | Create, execute and delete; replies wait for durability; U-7 refusal rules; null ID on a refusal; one flush per batch; blocking replies | Pinned run loop, pipelined commit, nonblocking replies, admission budgets | 1,250 |
| WAL and recovery | Format 3 frames, end-of-log rule, four-slot superblock, placement check, full replay | Record flags and atomic groups, several streams, reclaim, spares | 1,540 |
| Checkpoints | None. A directory with a checkpoint is refused (`rust/src/shard.rs:162`) | Write, recover, WAL deletion, pacing, change of shard count | 730 |
| Multi-shard and cross-shard dispatch | None (one shard) | Slot map, rings, batching, per-caller order | 1,000 |
| Index | None | Email index and durable lookups | 300 |
| Transfers and follow-ups | Account type without transfers | Transfers, follow-up intake, atomic groups | 600 |
| Client protocol and sessions | EXEC, CREATE, DELETE, TOPOLOGY; empty CLUSTER; loopback only | OPEN, sequenced requests, session expiry, INDEX, output and connection limits | 1,150 |
| Lease blocks and ObjectID authority | Mints from a local counter (`shard.rs:231`), which C++ removed under LB-1 | Blocks from a named authority, lineage and rebind checks | 250, plus tools |
| Replication | None | Stream, catch-up, seeding, history and authority IDs | 1,880 |
| Primary leases, failover, two copies | None | Leases, restart yield, promotion guard, role record, two-copy rule | in tools, 720+ |
| Witnesses | None | Placement, health, ballots, lease authority | 1,870 |
| Clusters and slot moves | None | Node links, cross-node exchange, map, move states | 3,400 |
| Port authentication and TLS | None | Mutual TLS 1.3 on client, member, witness and admin ports | 850 |
| Tools and tests | Differential, crash, fault, recovery and cross-engine tests; 54 pass | Admin port, STATUS, `snc_ctl` support, the C++ process tests | 30,200 of C++ tests |

**Checks run for this plan** (container, `407207aa`; Rust is unchanged since):

- The Rust suite passes (54 of 54). The differential test passes on three seeds. The cross-engine tests pass (5 of 5).
- **Rust defect found.** Write 20 acknowledged objects, stop, rename the only segment to `junk.wal` and start again:
  the server starts and serves 0 of 20 objects without an error. `wal.rs:153` skips names it cannot parse. C++ refuses
  such names since #353 and #382. It takes an outside rename to cause this. Stage 0 closes it.
- Rust ignores a `role` file that says `standby`, and a second WAL stream directory, and serves the data. Today only
  the checkpoint refusal keeps it from opening a normal C++ directory (INF). Stage 0 must replace that accident with a
  rule: refuse any file or record it does not understand.
- One client that never reads its replies blocks every other client (D-8, one run, 8 seconds).
- C++ refuses to open a Rust directory, because Rust does not write the I/O-fence record C++ requires (AFR-R-49). The
  cross-engine tests compare the logs and superblocks, not a server start on the other engine's directory.
- `tests/test_system_objects.py`, run with the Rust server in place of `snc_server`, stops at "server up", because the
  Rust server lacks the C++ command line and admin port. 40 Python test files name `snc_server`, and 22 of those name
  no debug hook themselves (FACT, by search). They are the best ready-made test suite, so the Rust server gets the
  same command line and STATUS text.

## 3. Rules for the build

1. **Written from the contracts, not from the C++ code.** C++ is the oracle for behavior. The contract wins where
   they differ, and the difference gets a ledger row (section 5).
2. **Same bytes until F2.** Disk format 3, client wire v0, `SNCREPL6`, `SNCSEED4` and the witness and admin text do not
   change. A Rust node can then pair with a C++ node, and every fault test can run mixed. Format improvements (AFR-D-06
   and others) come after F2, once, in one engine.
3. **Bytes on paper first.** AFR-G-49 requires every durable format and message to be specified in bytes before a
   second implementation exists. Each stage starts with its byte specification and shared test vectors.
4. **Minimal unsafe code and minimal outside libraries, only as required.** This is a preference, not a ban. New Linux
   calls (epoll, CPU pinning) go into the one existing module, `rust/src/sys.rs`. A sync thread comes before io_uring,
   which is added only if a measurement shows the need.
5. **Leave out what only C++ history needs** (RB-4).

## 4. Stages and exit criteria

Every stage ends with the same gate, plus its own line below:

- the differential test is extended to the new requests and passes in CI on fixed and random seeds;
- the C++ process tests for that capability pass with the Rust binary, or a listed test says why it cannot;
- a crash test at each new write step loses nothing acknowledged, and a deliberately broken build fails that test;
- no ledger row marked for the stage is open, and Codex and Duet approve each PR at its exact head.

| Stage | Slices | What is built | Own exit criterion |
|---|---|---|---|
| **0. Catch up** | 3 | (a) Refuse unknown names, roles and records; write the I/O-fence record; correct stale lines in `rust/README.md`. (b) Byte specifications and pinned hash vectors (AFR-R-30). (c) C++ command line and STATUS subset; process tests runnable against either binary | Rust refuses every damaged or foreign one-shard directory that the C++ tests refuse; each server starts on the other's fresh one-shard directory or refuses it by name |
| **1. Execution** | 5 | Nonblocking server with output and connection limits; pinned loop; pipelined commit; several shards with rings; per-caller order, batching and admission | A stalled client does not delay others; order test (RO-1 to RO-5) passes; ring checked by exhaustive interleaving; data opens in both engines at 1, 2 and 4 shards |
| **2. Durable state** | 4 | Atomic groups; checkpoints and recovery; WAL reclaim, spares and pacing; change of shard count | Each engine recovers the other's checkpointed directory to the same objects; crash at every checkpoint step; `dm-log-writes` run repeated |
| **3. Single node: F1** | 6 | Sessions and OPEN; index; transfers; follow-up intake; lease blocks from a named authority; admin port, backup and restore | Retry, index, transfer-conservation and lease tests pass; no ID is ever issued twice across crashes |
| **4. Pair: F2** | 12 | Replication; catch-up and seeding; history and authority checks; primary leases; restart yield, promotion and term adoption; two-copy rule and STATUS. In parallel: witness (3), TLS on all ports (3) | The failover, partition and restart suites pass for Rust/Rust, Rust/C++ and C++/Rust pairs, with C++ and with Rust witnesses |
| **5. Cluster: F3** | 6 | Node links; cross-node exchange; cluster map; slot-move states; recovery of a move; admission and lineage checks | The move, exchange and cluster suites pass; no object is lost or served by two groups under crashes and cuts |

**What runs in parallel.** Stages 0, 1 and 2 are mostly one line of work, because each changes the shard's core.

- During Stages 1 and 2, separate threads can write byte specifications, the test runner, the witness and TLS. None of
  them touches the shard.
- In Stage 3, sessions, the index, lease blocks and the admin port can each have a thread. Transfers and intake are
  one thread and need the atomic groups.
- In Stage 4, the replication stream comes first. Leases and promotion, and the two-copy rule, follow it.
- More than three or four threads will not help, because review is the limit (section 6).

**What each stage needs from cody**

| Stage | Contract decisions | R640 |
|---|---|---|
| 0 | none beyond section 8 | none |
| 1 | none | none |
| 2 | none | one session: the counted single-shard and commit comparison from the older plan |
| 3 | whether a retry is bound to its request (AFR-R-05); whether a follow-up may decide on a delete that is not yet durable (X-21) | one session: multi-shard throughput and recovery; power-loss check of the SSD |
| 4 | TLS library; whether a Rust witness may use today's protocol (RB-5) | one session: failover and pair throughput, with the second node's hardware agreed first |
| 5 | session behavior across a slot move (AFR-R-20) | none planned |

R640 work does not block the next stage's code. It blocks only the claim that depends on it.

## 5. Contracts Rust must meet, and gaps it must not copy

This table is also the **ledger**. Each C++ behavior fix made during the build adds or changes a row in the same PR,
marked with the Rust stage it belongs to. A stage cannot close with an open row.

| Stage | Contract and design | C++ fixes to meet | Gaps still open in C++ that Rust must not copy |
|---|---|---|---|
| 0 | [WAL format](WAL_FORMAT_V1.md), [end-of-log design](AFR_D02_END_OF_LOG_DESIGN.md), AFR-G-49 | Stream names #353; size limits #360; read errors #367; segment names #382; placement #640 | No refusal of a file system without direct I/O (AFR-R-54, needs its own go); damage in the newest flush is not detectable on one copy (AFR-D-02 residual) |
| 1 | [U-7](U7_REFUSAL_DURABILITY.md), [request order](AFR_REQUEST_ORDER_DESIGN.md), [CROSSCORE](CROSSCORE.md) | U-7 #268; output limits #297; refused batch #726; order #729 | A request that ran but could not report answers `E_NO_MEMORY`, which reads as "did not run" (AFR-R-25) |
| 2 | [CORE_CONTRACTS](CORE_CONTRACTS.md) 13A, [backpressure](CHECKPOINT_BACKPRESSURE_DESIGN.md), [stale image](AFR_CKPT_STALE_IMAGE.md), [atomic groups](AFR_R33_DISPOSITION.md) | Reclaim checks #415; spares #565, #572; checkpoint digest #647; history ID #266 | Remap writes before its checkpoint record (X-8); checkpoint `max_lsn` too low for later truncation (X-7) |
| 3, clients | [Session expiry](AFR_SESSION_EXPIRY.md), [RETRIES](RETRIES.md), [index](AFR_R36_INDEX_DESIGN.md) | System objects #286; short prefix #293; index durability #309; sessions #706 | A retry is not checked against the original request (AFR-R-05) |
| 3, transfers | [TRANSFERS](TRANSFERS.md), [intake](FOLLOWUP_INTAKE_DESIGN.md) | Atomic groups #266 | Undurable delete seen by a follow-up (X-21) |
| 3, identity | [Lease reuse](AFR_LEASE_REUSE.md), [first start](AFR_LEASE_BLOCKS_FIRST_START.md), [refound](AFR_AUTHORITY_REFOUND.md), [backup](BACKUP_RESTORE.md) | Lease blocks #269, #512, #521, #534; refound #490, #495; backup test #667 | A witness majority restored from old state can issue a block twice (AFR-R-19); the refound procedure's stated limit (RF-2) |
| 4, copying | [REPLICATION](REPLICATION.md), [space lineage](AFR_SPACE_LINEAGE.md), [two copies](AFR_TWO_COPY_DEFAULT.md) | Stray connect #296; catch-up readers #387; failed standby start #424; pair rules #671; two copies #717, #719, #721; ping delay #728 | Unlimited standby receive buffer (AFR-R-15); undeclared put-back of an old copy (**AFR-R-55**) |
| 4, authority | [Primary lease](AFR_PRIMARY_LEASE_DESIGN.md), [restart yield](AFR_RESTART_YIELD_DESIGN.md) | Leases #620, #644; promotion guard #692 | Emptied primary hides acknowledged data (**AFR-R-59**, design PR 732); a returned standby of an older term is READY but cannot be promoted (**AFR-R-60**, design PR 734); fencing and promotion are weak without witnesses (AFR-R-12, 13) |
| 4, witness | [CONTROL_PLANE](CONTROL_PLANE.md), [PAXOS_BALLOTS](PAXOS_BALLOTS.md) | None listed | A witness restored from an old state file (AFR-R-19, AFR-D-13); a read costs a write round (AFR-R-31) |
| 4, TLS | [Port authentication](PORT_AUTHENTICATION_DESIGN.md) PA-1 to PA-6 | #332, #344, #357 | None known |
| 5 | [CLUSTER](CLUSTER.md), [cluster admission](AFR_CLUSTER_ADMISSION.md), [exchange](CROSS_NODE_EXCHANGE_DESIGN.md) | Kept connections #419; admission #445, #465, #475; node links #589 | Sessions do not move with a slot (AFR-R-20); UUID checked after the barrier (AFR-R-26); no re-send timer for follow-ups (AFR-R-27) |

For an open gap, "not copy" means one of two things. Where the correct behavior is already decided, Rust builds it
and C++ is marked as the known violation. Where it is not decided, Rust refuses the case and the gap is listed as a
limit of that stage.

## 6. Size, and how the dates were estimated

**FACT, from GitHub.** 40 engine PRs merged between 12-18 and 12-27, between 1 and 7 a day. The median time from open
to merge was 2.7 hours; the slowest took 32 hours, when Codex had reached its usage limit. The six cluster-admission
slices took about 33 hours, and the four restart-yield slices about 13 hours. The first Rust slice (2,679 lines) merged
within an hour of its go.

**INF.** 36 slices at two to four merged Rust slices a day is 9 to 18 working days without a stop, and the low
end assumes same-day reviews and merge taps. Stages 1 and 2 are nearly serial, so they set the pace. The ranges in
section 1 add time for stage gates, defects found on the way and days without reviews.

What could make this wrong:

- **Hardening took longer than building in C++.** Most C++ work since 12-13 repaired cases found after the feature
  existed. Rust starts with those cases as tests, which should save much of that time, but it will have new defects of
  its own. F2 and F3 are therefore much less certain than F1.
- **Review is the limit, not writing.** One reviewer at a usage limit stops the line. The remedy is few, coherent PRs,
  not more threads.
- **Slices here are larger** than most C++ slices of the last two weeks, so a review can take longer than 2.7 hours.
- **Reusing the C++ process tests is unproven.** Those that need debug hooks may need changes. Stage 0 measures this.
- **Performance is unknown.** Early numbers were exploratory and Rust recovery was slower (X-12). A stage closes on
  correctness, but a large gap at an R640 session could add work.

## 7. C++ while Rust is built

**Continues:**

- the work cody has already approved: PR 722 (records), the AFR-R-59 build, and the AFR-R-60 build and runbook. C++ is
  the oracle for Stage 4, so these are worth finishing;
- a fix for a **confirmed, reproduced** defect that loses or corrupts acknowledged data, issues an ID twice, or lets
  two primaries serve;
- keeping its CI green, since every Rust stage is tested against it.

**Stops:** new C++ features, searches for further C++ gaps, C++ performance work and C++ R640 runs. Other defects are
recorded as ledger rows for Rust and not fixed in C++.

**How a C++ fix reaches Rust.** The C++ PR must contain the failing case as a process-level test or a byte vector that
can run against either engine, and a ledger row naming the Rust stage. If Rust already has that capability, a Rust PR
follows before the next Rust slice merges. If not, the test waits as part of that stage's exit gate.

At F2, C++ fixes stop except where a defect would make it a wrong oracle for Stage 5. At F3 the C++ engine is frozen
and its evidence is kept.

## 8. Decisions for cody

Codex and Duet: please answer yes, no or defer for each.

| # | Decision | Recommendation |
|---|---|---|
| **RB-1** | Adopt this plan, with **one build go per stage**. Slices inside a stage still need both reviews and a merge tap. The first go covers Stages 0 and 1 | **Yes.** A go per slice would mean 36 stops |
| **RB-2** | Freeze C++ as section 7 says, from the go | **Yes.** Without it the dates do not hold |
| **RB-3** | Keep today's bytes on disk and on the wire until F2 | **Yes.** It makes C++ a live check and allows mixed pairs |
| **RB-4** | Do not build in Rust: the Seastar runtime, upgrade paths for old C++ directories (`--adopt-role`, `--io-fence-adopt`), the `legacy` switches, pairs without witnesses, asynchronous pairs, and standby reads | **Yes.** Each can be added later if a use appears. A pair without witnesses is where most of the open authority gaps are |
| **RB-5** | Build the Rust witness in Stage 4 with today's protocol and today's documented limit on restored state files (AFR-R-19). The holds on raft-rs and on final acceptance of the protocol stay | **Yes.** It is testable against the C++ witness. If deferred, F2 ships with the C++ witness |
| **RB-6** | Choose the TLS library before the TLS slices, from a short measured comparison of the pinned OpenSSL and a Rust library | **Defer** until Stage 1 is under way. Writing our own TLS is not proposed |
| **RB-7** | Rust becomes the default engine at F2, not at F1 | **Yes.** At F1 it cannot yet protect data against the loss of a machine |

## 9. Attempts to break this plan

| Attack | Result |
|---|---|
| Copying C++ bytes copies its mistakes | Partly true. Known mistakes are in section 5. Changing bytes and engine together would leave no oracle, so formats wait until F2 |
| Build replication first, since it is the hardest part | Rejected. It ships WAL records of several shards, with atomic groups and checkpoints for seeding, so Stages 1 and 2 must exist first |
| Stop C++ completely | Rejected. AFR-R-59 and AFR-R-60 are reproduced failures in the very area Stage 4 is tested against |
| Skip F1 and count only F2 | F1 needs no extra slice, since all of it is needed for F2. It gives cody an early, usable check of the rate |
| Rust opens a live C++ directory by mistake once it reads checkpoints | Real. Stage 0 adds the refusal rule before Stage 2 removes the accident that protects it today |
| Differential tests miss a defect that both engines share | Real. That is why each stage also has crash tests and a deliberately broken build, and why the contract, not C++, decides |
