# Finishing the Rust engine: build plan

**Status: ACCEPTED, revision 3, 2026-12-27** ([owner decision](handoff/RUST_Build_Owner_Decision.md)). Stage 0 is under
way. Stage 1 follows once the new estimate is posted. RB-6 (TLS library) and RB-7 (default engine) are deferred. Later
stages and R640 runs each need their own go.

This is the one plan for the Rust engine. It replaces the build order, Stage C outline and per-slice
gates of [RUST_CXX_COMPARISON_PLAN.md](RUST_CXX_COMPARISON_PLAN.md). That document stays in force for how the two
engines are measured (its sections 5.4 and 6) and as the record of discrepancies up to 2026-12-12.

Labels: **FACT** = read in the code at `497cb7d3` or run; **INF** = inferred. All sizes and dates are INF.

## 1. The answer

**Why it feels further away (FACT).** Between 2026-12-10 and 2026-12-27, 75 commits on `main` touched the C++ engine
(`src`, `include`, `tools`) and 22 touched `rust/`. None added a Rust capability after the server slice of
2026-12-10; they were correctness fixes and tests. Rust has 2,336 lines against about 30,300 in C++. It serves one
shard, without checkpoints, sessions, an index, transfers, replication or TLS.

**The requirement.** cody, 2026-12-27 13:27 UTC, verbatim ("REST" is his phone's spelling of Rust):

> Yeah, the REST implementation must match current C++ in every way. There's a GitHub called Rust Anything that you can
> refer to that's used for exactly what we're doing here.

Section 3 says how this plan reads "in every way", and section 10 what Rust Anything offers. Revision 2 changes the
plan accordingly: nothing in C++ is left out unless cody exempts it, and open C++ gaps are fixed in both engines.

Revision 3 answers Codex's review of revision 2 (HOLD at `46ddc00a`, PR 736): lease blocks move into Stage 1, ahead of the
first shared data directory; the estimate is redone after Stage 0; the adoption flags are built; and the switch of the
default engine becomes its own decision after F2.

**What to do.** Make Rust the main line of work now. Limit C++ to serious defects and to the gaps that must be settled in
both engines. Build in five stages after a short catch-up stage, with the same bytes on disk and on the wire as C++, so
that C++ can check every stage. Give one go per stage instead of one per slice.

**When.** There are three finish lines, counted from cody's go:

| Finish line | What it means | Rust slices | C++ gap slices | Elapsed (INF) |
|---|---|---|---|---|
| **F1** | Rust matches C++ for a single node | about 19 | about 5 | 1 to 3 weeks |
| **F2** | Rust matches C++ for pairs, with and without witnesses. The earliest point at which Rust can become the default for single nodes and pairs (RB-7) | about 33 | about 9 | 2 to 5 weeks |
| **F3** | Rust matches C++ in every way, with clusters and slot moves; C++ becomes a frozen reference | about 39 | about 12 | 3 to 7 weeks |

Counts are running totals.

The basis and its weak points are in section 6. The dates hold only if the limit on C++ work (RB-2) holds, because the two
engines share the same reviewers and the same merge taps. Treat the ranges as a planning scenario.
They are redone after Stage 0, from the behavior list, and again after the first shared data directory in Stage 1, from
measured review time, rework and waiting.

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
- C++ refuses to open a Rust directory, because Rust does not write the I/O-fence record C++ requires (AFR-R-49). Behind
  that is a second refusal (Codex; confirmed in the code): Rust mints IDs from its own counter, and C++ never accepts a
  directory with counter history (AD-1, `engine.cpp:279`). Both refusals are right and stay. The
  cross-engine tests compare the logs and superblocks, not a server start on the other engine's directory.
- `tests/test_system_objects.py`, run with the Rust server in place of `snc_server`, stops at "server up", because the
  Rust server lacks the C++ command line and admin port. 40 Python test files name `snc_server`, and 22 of those name
  no debug hook themselves (FACT, by search). They are the best ready-made test suite, so the Rust server gets the
  same command line and STATUS text.

## 3. Rules for the build

1. **Match C++ in every way.** This is the coordinator's reading of cody's words, open to objection from Codex, Duet
   and cody (RB-8): for the same input, configuration and fault, Rust gives the same observable behavior and the same
   guarantees as current C++. Observable means replies and status codes, bytes on disk and on the wire, command line,
   exit statuses, admin and STATUS text, start-up refusals, and what survives a crash or failover. It does not mean the
   same internal structure, log wording or timing. Rust is written from scratch, not translated.
2. **A known C++ defect is not copied. It is settled once and fixed in both engines**, so that they still match. Where
   the two differ, the accepted contract decides which one is wrong.
3. **Same bytes until F2.** Disk format 3, client wire v0, `SNCREPL6`, `SNCSEED4` and the witness and admin text do not
   change, except where settling a gap in section 5 needs it, and then in both engines together. A Rust node can then
   pair with a C++ node, and every fault test can run mixed. Format improvements (AFR-D-06 and others) come after F2.
   Byte-for-byte comparison uses fixed inputs. Generated UUIDs, leases and timestamps, and results that may differ under
   concurrency, are compared under controlled inputs or against the contract's invariant.
4. **Bytes on paper first.** AFR-G-49 requires every durable format and message to be specified in bytes before a
   second implementation exists. Each stage starts with its byte specification and shared test vectors.
5. **Minimal unsafe code and minimal outside libraries, only as required.** This is a preference, not a ban. New Linux
   calls (epoll, CPU pinning) go into the one existing module, `rust/src/sys.rs`. A sync thread comes before io_uring,
   which is added only if a measurement shows the need.
6. **Nothing is left out silently.** A C++ behavior is matched, or cody has exempted it by name (RB-4).

## 4. Stages and exit criteria

**Every stage ends with the same gate: shown equivalence with current C++ for everything the stage covers.** Together the
stages cover every row of section 2. A stage closes when:

- every C++ behavior on the **behavior list** for that stage has a test that runs on both engines and gives the same
  result, or an exemption by cody. Stage 0 makes the list from the C++ source: each request, status code, flag, admin
  verb, STATUS field, exit status, durable file and start-up refusal;
- C++ line and branch coverage, measured while the shared tests run, shows no unexplained C++ code in the stage's area;
- the differential test is extended to the new requests and passes in CI on fixed and random seeds;
- the C++ process tests for that capability pass with the Rust binary. A skipped test needs equivalent evidence or a
  waiver by name from cody;
- a crash test at each new write step loses nothing acknowledged, and a deliberately broken build fails that test;
- the result names both commits and the configuration; a later change to either makes the affected results stale until
  they are rerun. Accepted limits are listed apart from open defects;
- no ledger row marked for the stage is open, and Codex and Duet approve each PR at its exact head.

| Stage | Slices | What is built | Own exit criterion |
|---|---|---|---|
| **0. Catch up** | 4 | (a) Refuse unknown names, roles and records; correct stale lines in `rust/README.md`. (b) Byte specifications and pinned hash vectors (AFR-R-30). (c) C++ command line and STATUS subset; process tests runnable against either binary. (d) The behavior list, with the coverage run | Rust refuses every damaged or foreign one-shard directory that the C++ tests refuse; each engine reads the other's WAL and superblock offline to the same records; **the estimate is redone from the behavior list before Stage 1 starts** |
| **1. Identity and execution** | 6 | First, lease blocks from a named authority (the C++ witness), with the metadata C++ requires: authority ID, block range, role and I/O-fence record; the local counter is removed. Then nonblocking server with output and connection limits; pinned loop (`--cpus`); pipelined commit; several shards with rings; in-memory mode (no `--data-dir`); the `RESOURCES`, `GAUGES` and `AUDIT` answers that read the shard loop; per-caller order, batching and admission | A stalled client does not delay others; order test (RO-1 to RO-5) passes; ring checked by exhaustive interleaving; a Rust directory **with data** opens in C++ at 1, 2 and 4 shards and C++ keeps minting without repeating an ID; a directory with counter history is still refused by both |
| **2. Durable state** | 4 | Atomic groups; checkpoints and recovery; WAL reclaim, spares and pacing; change of shard count | Each engine recovers the other's checkpointed directory to the same objects; a directory passes both ways and back at 1, 2 and 4 shards, both keep minting and no ID repeats; crash at every checkpoint step; `dm-log-writes` run repeated |
| **3. Single node: F1** | 5 | Sessions and OPEN; index; transfers; follow-up intake; the rest of the one-node admin port (`KEEP`, `SNC_TRACE` lines), authority rebind, backup and restore | Retry, index, transfer-conservation and lease tests pass; no ID is issued twice across crashes, within the supported restore model (limits RF-2 and AFR-R-19) |
| **4. Pair: F2** | 14 | Replication; catch-up and seeding; history and authority checks; primary leases; restart yield, promotion and term adoption; two-copy rule and STATUS (`writes_waiting`); pairs without witnesses, asynchronous pairs and standby reads (2). In parallel: witness (3), TLS on all ports (3) | The failover, partition and restart suites pass for Rust/Rust, Rust/C++ and C++/Rust pairs, with C++ and with Rust witnesses, and without witnesses |
| **5. Cluster: F3** | 6 | Node links; cross-node exchange; cluster map; slot-move states; recovery of a move; admission and lineage checks | The move, exchange and cluster suites pass; no object is lost or served by two groups under crashes and cuts |

**What runs in parallel.** Stages 0, 1 and 2 are mostly one line of work, because each changes the shard's core.

- During Stages 1 and 2, separate threads can write byte specifications, the test runner, the witness and TLS. None of
  them touches the shard. Building the witness or TLS early needs to be named in the go (RB-1).
- In Stage 3, sessions, the index and the admin port can each have a thread. Transfers and intake are
  one thread and need the atomic groups.
- In Stage 4, the replication stream comes first. Leases and promotion, and the two-copy rule, follow it.
- More than three or four threads will not help, because review is the limit (section 6).

**What each stage needs from cody**

| Stage | Contract decisions | R640 |
|---|---|---|
| 0 | the file-system refusal (AFR-R-54) | none |
| 1 | a distinct status for "ran, but outcome unknown" (AFR-R-25) | none |
| 2 | none | one session: the counted single-shard and commit comparison from the older plan |
| 3 | whether a retry is bound to its request (AFR-R-05); whether a follow-up may decide on a delete that is not yet durable (X-21) | one session: multi-shard throughput and recovery; power-loss check of the SSD |
| 4 | AFR-R-15, 31 and 55, and the witnessless cases (AFR-R-12, 13); TLS library; whether a Rust witness may use today's protocol (RB-5) | one session: failover and pair throughput, with the second node's hardware agreed first |
| 5 | session behavior across a slot move (AFR-R-20) | none planned |

R640 work does not block the next stage's code. It blocks only the claim that depends on it.

## 5. Contracts Rust must meet, and gaps it must not copy

This table is also the **ledger**. Each C++ behavior fix made during the build adds or changes a row in the same PR,
marked with the Rust stage it belongs to. A stage cannot close with an open row.

| Stage | Contract and design | C++ fixes to meet | Gaps still open in C++ that Rust must not copy |
|---|---|---|---|
| 0 | [WAL format](WAL_FORMAT_V1.md), [end-of-log design](AFR_D02_END_OF_LOG_DESIGN.md), AFR-G-49 | Stream names #353; size limits #360; read errors #367; segment names #382; placement #640 | No refusal of a file system without direct I/O (AFR-R-54, needs its own go); damage in the newest flush is not detectable on one copy (AFR-D-02 residual); missing newest WAL segments, or an emptied newest one, start silently with fewer objects, and their LSNs are given out again (run on both servers, 2026-12-27; since Stage 2 both refuse when the log then ends before what the checkpoint holds). Known gap for one lost newest segment: [end-of-log design](AFR_D02_END_OF_LOG_DESIGN.md) lines 81, 442 and 471 (open under D02-2 and D02-3; reuse is AFR-R-03). Several lost at once are outside the fault model: [durability contract](AFR_001_DURABILITY_CONTRACT.md) line 95, FM-7. Texts older than the code (read, PR 741): superblock and manifest in execution spec section 12, format number in CORE_CONTRACTS section 1, and the superblock and `FileHeader.seq` comments in `wal_format.h` |
| 1 | [U-7](U7_REFUSAL_DURABILITY.md), [request order](AFR_REQUEST_ORDER_DESIGN.md), [CROSSCORE](CROSSCORE.md) | U-7 #268; output limits #297; refused batch #726; order #729 | A request that ran but could not report answers `E_NO_MEMORY`, which reads as "did not run" (AFR-R-25); `snc_server` aborts (SIGABRT) when its client port is taken, against D4, where Rust exits 1 (found by running, PR 742, not fixed); out of descriptors, `snc_server` retries accept without pause and uses a whole CPU (2.98 s of 3 s, one run; also with idle clients), where Rust rests its listener 100 ms; `Engine::stop` can hang for ever: a shard waits for an answer from another that the runtime has already ended (`src/native/runtime.cpp`; `test_request_order` hung over 30 minutes and a small program 4 of 4 on the coverage build, no data loss seen; `snc_server` on SIGTERM too: 8 of 12 stops with 4 shards under cross-shard load had not ended after 30 s, run by a reviewer of PR 814, and 19 of 24 in Duet's runs). In Rust no shard ends before every shard has its answers, and `rust/tests/server.rs` stops it under cross-shard load |
| 2 | [CORE_CONTRACTS](CORE_CONTRACTS.md) 13A, [backpressure](CHECKPOINT_BACKPRESSURE_DESIGN.md), [stale image](AFR_CKPT_STALE_IMAGE.md), [atomic groups](AFR_R33_DISPOSITION.md) | Reclaim checks #415; spares #565, #572; checkpoint digest #647; history ID #266 | Remap writes before its checkpoint record (X-8); checkpoint `max_lsn` too low for later truncation (X-7). Read in source, to be reproduced before any fix (PR 741): `scan_stream` does not check that the first segment it reads starts at the LSN its header and name give. A C++ crash can leave a `spare.tmp` with a valid header: C++ takes it for the segment it names and refuses it if that shows a gap, Rust refuses it until this stage |
| 3, clients | [Session expiry](AFR_SESSION_EXPIRY.md), [RETRIES](RETRIES.md), [index](AFR_R36_INDEX_DESIGN.md) | System objects #286; short prefix #293; index durability #309; sessions #706 | A retry is not checked against the original request (AFR-R-05) |
| 3, transfers | [TRANSFERS](TRANSFERS.md), [intake](FOLLOWUP_INTAKE_DESIGN.md) | Atomic groups #266 | Undurable delete seen by a follow-up (X-21, settled as S3-2). Found by slice C and corrected in both engines: a received transfer stayed on record for good once its source was deleted and the server restarted (S3-5); a deposit could take the room a refund needs, and the balance wrapped below zero (S3-6) |
| 1 and 3, identity | [Lease reuse](AFR_LEASE_REUSE.md), [first start](AFR_LEASE_BLOCKS_FIRST_START.md), [refound](AFR_AUTHORITY_REFOUND.md), [backup](BACKUP_RESTORE.md) | Lease blocks #269, #512, #521, #534; refound #490, #495; backup test #667 | A witness majority restored from old state can issue a block twice (AFR-R-19, settled once for Stages 1, 3 and 4); the refound procedure's stated limit (RF-2) |
| 4, copying | [REPLICATION](REPLICATION.md), [space lineage](AFR_SPACE_LINEAGE.md), [two copies](AFR_TWO_COPY_DEFAULT.md) | Stray connect #296; catch-up readers #387; failed standby start #424; pair rules #671; two copies #717, #719, #721; ping delay #728 | Unlimited standby receive buffer (AFR-R-15); undeclared put-back of an old copy (**AFR-R-55**) |
| 4, authority | [Primary lease](AFR_PRIMARY_LEASE_DESIGN.md), [restart yield](AFR_RESTART_YIELD_DESIGN.md) | Leases #620, #644; promotion guard #692 | Emptied primary hides acknowledged data (**AFR-R-59**, [design](AFR_EMPTY_PRIMARY.md), build approved); a returned standby of an older term is READY but cannot be promoted (**AFR-R-60**, design PR 734, build approved); fencing and promotion are weak without witnesses (AFR-R-12, 13); `snc_server --rejoin` renames the data directory, and `--control` writes `node` and `placement`, before the directory lock is taken, so a second start on a running standby moves its directory away: it still confirms writes and reads READY but cannot be promoted (found by running, 2026-12-27; no acknowledged write lost; no C++ change authorized). Rust takes the lock before it moves or writes anything |
| 4, witness | [CONTROL_PLANE](CONTROL_PLANE.md), [PAXOS_BALLOTS](PAXOS_BALLOTS.md) | None listed | A witness restored from an old state file (AFR-R-19, AFR-D-13); a read costs a write round (AFR-R-31); a host name in `--peers` is accepted at start and then never dialed, so a witness given `localhost:P` answers every request "no quorum" (found by running, 2026-12-27; `ha::ask_once` takes only address literals). Refuse it at start or resolve it, the same in both engines |
| 4, TLS | [Port authentication](PORT_AUTHENTICATION_DESIGN.md) PA-1 to PA-6 | #332, #344, #357 | None known |
| 5 | [CLUSTER](CLUSTER.md), [cluster admission](AFR_CLUSTER_ADMISSION.md), [exchange](CROSS_NODE_EXCHANGE_DESIGN.md) | Kept connections #419; admission #445, #465, #475; node links #589 | Sessions do not move with a slot (AFR-R-20); UUID checked after the barrier (AFR-R-26); no re-send timer for follow-ups (AFR-R-27) |

**An open gap is settled when Rust reaches it.** The stage first brings the gap to Codex, Duet and cody as one question
with a recommendation. Then the same rule is built in both engines, with one shared test. If cody decides to leave a gap
open, both engines keep the same stated limit, and the test pins it.

## 6. Size, and how the dates were estimated

**FACT, from GitHub.** 40 engine PRs merged between 12-18 and 12-27, between 1 and 7 a day. The median time from open
to merge was 2.7 hours; the slowest took 32 hours, when Codex had reached its usage limit. The six cluster-admission
slices took about 33 hours, and the four restart-yield slices about 13 hours. The first Rust slice (2,679 lines) merged
within an hour of its go.

**INF.** 51 slices (39 Rust, 12 C++) at two to four merged a day is 13 to 26 working days without a stop, and the low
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
- **"In every way" may be larger than the inventory.** The behavior list of Stage 0 will show it. If the list adds work,
  the estimate is revised then, openly.
- **Recent fixes do not prove the same rate for whole subsystems** (Codex), so the estimate
  is redone twice early on.
- **The gap count is a guess.** Some of the 12 C++ slices may become a stated limit, and some may need two PRs.
- **Performance is unknown.** Early numbers were exploratory and Rust recovery was slower (X-12). A stage closes on
  correctness, but a large gap at an R640 session could add work.

## 7. C++ while Rust is built

**Continues:**

- the work cody has already approved: PR 722 (records); the AFR-R-59 build (ED-6, cody 2026-12-27 12:50 UTC); the
  AFR-R-60 runbook and build (ST-3, 13:11 UTC; ST-4, 13:22 UTC, after PR 735 was written). Their owner records land with
  those PRs and are not on `main` yet. C++ is the oracle for Stage 4, so these are worth finishing;
- a fix for a **confirmed, reproduced** defect that loses or corrupts acknowledged data, issues an ID twice, or lets
  two primaries serve;
- keeping its CI green, and the C++ side of any matched benchmark, since every Rust stage is tested against it;
- an open gap in section 5, when the Rust stage that needs it has settled it, so that both engines stay the same.

**Stops:** new C++ features, searches for further C++ gaps, C++ performance work and C++ R640 runs. A new minor defect
becomes a ledger row and waits for its stage.

**How a C++ fix reaches Rust.** The C++ PR must contain the failing case as a process-level test or a byte vector that
can run against either engine, and a ledger row naming the Rust stage. If Rust already has that capability, a Rust PR
follows before the next Rust slice merges. If not, the test waits as part of that stage's exit gate.

At F3 the C++ engine is frozen and its evidence is kept.

## 8. Decisions for cody

Codex and Duet: please answer yes, no or defer for each.

| # | Decision | Recommendation |
|---|---|---|
| **RB-1** | Adopt this plan, with **one build go per stage**. Slices inside a stage still need both reviews and a merge tap. The first go covers Stages 0 and 1 and an early start on the Rust witness. Stage 1 starts only after the Stage 0 list and new estimate have been shown to cody | **Yes.** A go per slice would mean about 50 stops |
| **RB-2** | Limit C++ work as section 7 says, from the go | **Yes.** Without it the dates do not hold |
| **RB-3** | Keep today's bytes on disk and on the wire until F2 | **Yes.** It makes C++ a live check and allows mixed pairs |
| **RB-4** | Exempt two things from "every way": the Seastar runtime (a second C++ runtime with the same semantics) and the `legacy` measurement switches. Everything else is built, including pairs without witnesses, asynchronous pairs, standby reads, and the `--adopt-role` and `--io-fence-adopt` recovery flags | **Yes** |
| **RB-5** | Build the Rust witness for Stage 4 with today's protocol and today's documented limit on restored state files (AFR-R-19). The holds on raft-rs and on final acceptance of the protocol stay | **Yes.** It is testable against the C++ witness. If deferred, F2 ships with the C++ witness |
| **RB-6** | Choose the TLS library before the TLS slices, from a short measured comparison of the pinned OpenSSL and a Rust library | **Defer** until Stage 1 is under way; no TLS code before it. Writing our own TLS is not proposed |
| **RB-7** | When does Rust become the default engine? F2 is the earliest candidate, for single nodes and pairs only; clusters stay on C++ until F3 | **Defer** to its own decision at F2, on evidence for mixed-version recovery, rollback, security and measured performance ([readiness assessment](RUST_TRANSITION_READINESS.md)). Passing the tests alone does not switch it |
| **RB-8** | Confirm the reading of "match in every way" in section 3, rules 1 and 2: same observable behavior and guarantees, with known defects fixed in both engines instead of copied | **Yes.** Copying a known defect would put a data-loss case into new code on purpose |

## 9. Attempts to break this plan

| Attack | Result |
|---|---|
| Matching C++ copies its mistakes | Partly true. Known ones are in section 5 and are fixed in both. Unknown ones that both engines share stay hidden, except where a crash test or the contract exposes them. Changing bytes and engine together would leave no oracle, so formats wait until F2 |
| Build replication first, since it is the hardest part | Rejected. It ships WAL records of several shards, with atomic groups and checkpoints for seeding, so Stages 1 and 2 must exist first |
| Stop C++ completely | Rejected. AFR-R-59 and AFR-R-60 are reproduced failures in the very area Stage 4 is tested against |
| Skip F1 and count only F2 | F1 needs no extra slice, since all of it is needed for F2. It gives cody an early, usable check of the rate |
| Shared data directories work once Rust writes the I/O-fence record (revision 2) | **Broken by Codex.** C++ also refuses Rust's counter-minted history. Lease blocks now come first in Stage 1 |
| A directory passes from C++ to Rust in Stage 1 (revision 3) | **Broken while designing lease blocks.** C++ takes a checkpoint at the first start of every new directory (`Engine::recover`, step 8), so Rust cannot open one before it reads checkpoints. That half of the check moved to Stage 2 (correction of 2026-12-27, agreed by the coordinator) |
| Rust opens a live C++ directory by mistake once it reads checkpoints | Real. Stage 0 adds the refusal rule before Stage 1 writes C++-compatible metadata and Stage 2 removes the accident that protects it today |
| Differential tests miss a defect that both engines share | Real. That is why each stage also has crash tests and a deliberately broken build, and why the contract, not C++, decides |

## 10. What Rust Anything offers

**Which project.** [rustanything.ai](https://rustanything.ai/), the link cody gave, and its repository
[erkamyaman/rust-anything](https://github.com/erkamyaman/rust-anything), version 6.4.1 of 2026-12-27, MIT license.
Only its documentation was read. It was not installed or run.

**What it does (EXT).** It records what the original program does, replays the same inputs against the Rust version and
shows each difference ([README](https://github.com/erkamyaman/rust-anything/blob/main/README.md)). A "gate" then tries
new inputs, checks the build and tests, and says what was not shown.

**It cannot show SNC's equivalence as it is (EXT, except where marked).**

- C++ has no adapter, so it cannot analyze C++ source or compare single C++ functions. It can compare a C++ program only
  from outside ([STATUS](https://github.com/erkamyaman/rust-anything/blob/main/docs/STATUS.md)).
- From outside it compares command-line output or HTTP answers
  ([whole apps](https://github.com/erkamyaman/rust-anything/blob/main/docs/whole-apps.md)). SNC speaks its own binary
  protocol, which our differential test already drives on both engines (INF: wrapping SNC in a command-line client for
  this tool would add nothing to that test).
- Timing, memory and concurrency under load are not compared
  ([limits](https://github.com/erkamyaman/rust-anything/blob/main/docs/how-it-works.md#what-it-cant-catch)). I found no
  check of power loss, failover or two running nodes. Those are the core of SNC's guarantees.

**Ideas worth using, written ourselves.** Outside projects are for learning, not a dependency.

| Its idea ([how it works](https://github.com/erkamyaman/rust-anything/blob/main/docs/how-it-works.md), [confidence](https://github.com/erkamyaman/rust-anything/blob/main/docs/verification-confidence.md)) | Here |
|---|---|
| `obligations`: a list of what the original offers; the port is not finished while an item is open without a written waiver | The behavior list of Stage 0; only cody waives (RB-4) |
| `held-out`: new inputs that were not in the recording, to catch a port that only fits known cases | Random seeds in every CI run of the differential test, beside the fixed ones |
| `selftest` and `mutate`: plant a wrong port and require the check to refuse it | The deliberately broken build in every stage gate |
| `coverage`: look for what the recorded inputs never reached | C++ coverage measured while the shared tests run |
| `app handoff`: the original and the port must read each other's files | Stage 2: each engine recovers the other's directory |
| A recording goes stale when the original changes | Each result names its C++ commit |
| The first line of a pass names what was not shown | Every stage report starts with what was not tested |
