# Rust Stage 2 result: durable state

Status: **PROPOSED, for Codex, Duet and cody.** Revision 2 takes up the points in Codex's approval of `67368bca`
(PR 858, comment 8188675816) and Duet's of `8e9154b1` (`REVIEW_PR858_8e9154b1.md`): S2-12 is turned around, and two
sentences are more exact. Their answers are in section 5. Both engines at `a3d796d4`. Two pull requests are still open and belong
to the stage: 849 (C++ corrections, and the Rust half of S2-7) and 857 (tests). The stage closes after both.
Plan: `RUST_BUILD_PLAN.md` section 4. Design: `RUST_STAGE2_DESIGN.md`. Labels: RUN, READ, INF.

## 1. What a Rust server does now

`snc_rs_server` takes checkpoints as `snc_server` does (`--checkpoint-s`, the `--ckpt-*` flags, sync tokens), deletes the
log they cover, prepares spare segments, and starts with another number of shards than before. It reads and drops a
cut-off atomic group whole; no Rust operation writes groups before Stage 3. **A directory can go from C++ to Rust and
back, with checkpoints, at 1, 2 and 4 shards.**

It refuses more damaged directories than C++ of `main`: a lost end, first segment, stream or `wal/` (rules C, E, L, N).
PR 849 brings rules C, E and L to C++. Rule N (a directory without a checkpoint is accepted only if its first start provably
never finished) stays Rust's own; C++ instead takes a checkpoint before it serves when it finds none.

Not built, refused by name with exit 3: transfers, sessions and the index (Stage 3), pairs and TLS (4), clusters (5).

Pull requests: 834 (groups), 837 (checkpoints, recovery), 840 (reclaim, spares), 843 (pacing), 845 (number of shards);
tests: 851, 852, 857.

## 2. The exit criteria

| Criterion | State |
|---|---|
| Every behavior of the list has a test on both engines, or an exemption | **not yet**: 140 rows, 78 yes. PR 857 has tests for 16 more. The other 46 are named in section 3 |
| Coverage shows no unexplained C++ code in the stage's area | RUN on the C++ of PR 849 (`24852396`), every remainder explained (section 4) |
| Differential test extended, in CI on fixed and random seeds | yes: 19 tests with PR 857, 10 after Stage 1 |
| C++ process tests of the capability pass with Rust | `test_ckpt_cli.py`, and the new `test_ckpt_errors.py` on both. Every other one waits for a named later capability (`tests/rust_tests.txt`) |
| A crash test at each new write step | kill and I/O error at every step of a checkpoint, of a first start and of a change of the shard count, and kills of the next start (`ckpt_kill.rs`): nothing acknowledged lost |
| Broken builds are caught | 137 of Rust: 5 not caught, and one more only by a power-cut run (section 2.1) |
| Each engine recovers the other's checkpointed directory; both ways and back at 1, 2 and 4 shards; no ID repeats | `cross_engine.rs`, `differential.rs`; and 39 rounds in turn with 56 changes of the shard count: 136,500 account checks, none wrong (PR 845) |
| `dm-log-writes` repeated | with a checkpoint every second, 20 of 20 marks kept every acknowledged write; the same server without the syncs of its parts, 0 of 20 (run 52437346205) |
| No open ledger row | X-8 is closed in Rust: after a change of the shard count, the checkpoint comes before the server serves a client's write (the start itself writes history, lease data and empty segments before it). X-7 has no effect today and stays open (design section 5). #415, #565, #572, #647 and #266 are built and tested |
| Codex and Duet at each exact head | yes for 834, 837, 840, 843, 845 and 849; Duet for the test pull requests 851, 852 and 857. Heads that only took in main carry the approval (queue rule 7). 849 still needs cody's merge tap |

### 2.1 Broken builds that no test caught

| PR | Not caught | Why |
|---|---|---|
| 834 | 2 of 35: one half of the range test of a group's closing frame, each | the check before it and the order of flushes already imply that half |
| 837, 840 | 0 of 34, 0 of 11 | |
| 843 | 1 of 17: the drain phase is left early | only the reported times change; the same thread syncs after it wrote. (Parts never synced: caught by the power-cut run above) |
| 845 | 1 of 17: `wal/` not synced after new streams | only a power cut shows it |
| 852 | 1 of 11: an error from the sync of `ckpt/` ignored | in the test the next step syncs the same directory and ends the server. A real disk can report an error once and then succeed, so this is a gap of the test and no proof |
| 857 | 0 of 12 | |
| 849 (C++) | 0 of 28 tried; the directory sync after each removed segment was not tried | only a power cut shows it |

Not tried as builds: leaving out one of the two syncs of `history`, or syncing the log after it and not before (PR 834). No
test would fail; the order was checked with `strace`.

## 3. The behavior list, 140 rows

`rust/parity/behaviors.tsv` as judged in PR 855, at the time of this result: 78 `yes`, 49 `partial`, 13 `no`. PR 855
merged later (e6d81888) with PRs 849 and 857 judged too: 96, 40 and 12 of now 148 rows. The table has the current list.

### 3.1 The 49 `partial` rows

| Rows | What | What closes them |
|---|---|---|
| 16 | `flag.server.--ckpt-pacing`, `env.SNC_CKPT_SYNC_TOKENS`, `default.server.checkpoint_s`, `print.snc_server.ckpt-pacing-pacing-batch-min-us-35d4`, `print.snc_server.checkpoint-objects-in-wal-segments-deleted-18e2`, `contract.engine.start.type-catalog`, `contract.storage.log.covered-not-read`, `fatal.engine.checkpoint-part-differs-from-its-manifest-64be`, `fatal.storage.wal-spare-has-a-header-for-28fa`, `enum.gauges.CkptPhase.WALK`, `.DRAIN`, `.SYNC`, `enum.gauges.NodeCkptPhase.SHARDS`, `.COMMIT`, `.RECLAIM`, `enum.ckpt_pacer.Mode.CATCH_UP` | PR 857, once judged |
| 15 | failing system calls and damaged parts, where Rust's words differ or no test makes that call fail: `fatal.shard.create-checkpoint-part-failed-6ca0`, `fatal.shard.checkpoint-write-failed-c5bf`, `fatal.shard.checkpoint-fdatasync-failed-019f`, `fatal.storage.open-manifest-failed-5d2a`, `fatal.storage.rename-manifest-failed-ccf9`; of a spare: `fatal.storage.create-wal-spare-failed-d8ef`, `.size-wal-spare-failed-355e`, `.fsync-wal-spare-failed-f8a4`, `.rename-wal-spare-failed-22b2`, `.cannot-open-wal-spare-dfa1`, `.cannot-read-wal-spare-cdac`, `.adopt-wal-spare-failed-1100`; `refuse.shard.snc-recovery-invalid-object-image-for-c3ce`, `refuse.storage.checkpoint-part-differs-from-its-manifest-892c`, `refuse.storage.superblock-names-a-checkpoint-with-no-ac0c` | S2-9 |
| 9 | numbers and states that no run on both servers shows: `config.ckpt_wal_high_pct`, `default.snc.ckpt_wal_low_pct`, `config.ckpt_backlog_high_pct`, `default.snc.ckpt_backlog_low_pct`, `config.ckpt_warn_pct`, `config.ckpt_write_window`, `const.shard.kCheckpointChunk`; `enum.gauges.CkptPhase.SNAPSHOT` (begins and ends within one turn); `refuse.engine.the-shard-count-of-changed-too-4df4` (after 2^32 changes; each engine has its own test) | S2-10 |
| 3 | `file./ckpt`, `file./manifest.tmp`, `fatal.storage.wal-stream-flush-inside-an-atomic-a78e`: not every place is there, or no test shows the name or the text | the last with transfers (Stage 3), `file./ckpt` with seeds and backups (3, 4); `file./manifest.tmp` S2-10 |
| 6 | `contract.engine.ckpt.one-at-a-time` ("never beside a promotion", Stage 4); `guarantee.AFR-G-06`, `-10`, `-15`, `-18`, `-56` (transfers, sessions, pairs) | Stages 3 and 4 |

### 3.2 The 13 `no` rows

| Rows | Why | |
|---|---|---|
| `contract.shard.peer-record-group`, `text.engine.off-on-ff49` | transfers; `SNC_FOLLOWUP_INTAKE` | Stage 3 |
| `refuse.engine.checkpoint-pacing-need-1-walk-min-2fc1`, `refuse.engine.checkpoint-sync-tokens-need-0-unlimited-c9c1`, `refuse.engine.checkpoint-writeback-need-1-ckpt-write-2d4e` | only a program that uses the C++ library can reach them; the server refuses its flags first | S2-8 |
| `fatal.shard.checkpoint-short-write-of-bytes-chunk-ac98` | after a half-done write Rust writes the rest, C++ ends. Nothing is lost either way (RUN, `test_ckpt_errors.py`) | S2-8 |
| `fatal.engine.wal-stream-without-a-shard-under-312e`, `refuse.engine.a-superblock-copy-in-is-missing-4091` | Rust decides these cases by its rules L and N, in other words | S2-8 |
| `refuse.shard.snc-checkpoint-write-completed-twice-chunk-239a` | a C++ check of its own asynchronous writes; in Rust one thread writes a part | S2-8 |
| `const.shard.kCheckpointChunkMax`, `default.shard.window`, `time.engine.checkpoint`, `time.engine.finish_barrier` | inner numbers and waits of C++ | S2-8 |

### 3.3 Rows of Stage 1 that name Stage 2

`fatal.engine.record-in-the-wrong-shard-s-e404`, `guarantee.AFR-G-01`, `-02`, `-13` and `-47` waited here for
checkpoints, reclaim and the change of the shard count. That part is now built and tested. All but the first also wait
for a later stage; the list still has to be judged for the first.

### 3.4 Differences between the engines

| Case | C++ of `main` | Rust |
|---|---|---|
| The log ends early, or a first segment, a stream or `wal/` is gone | often starts with fewer objects | refuses. The same in both after PR 849 |
| A healthy C++ directory after a kill in the middle of a checkpoint | starts | can refuse; seen only with a group commit of 30 ms and more, never at the default (0 of 85). One C++ start cures it. Accepted by cody (2026-12-29 04:09 UTC); gone after 849 |
| A change of the shard count, cut short (AFR-R-65) | 22 of 68 starts refused, no data lost | 68 of 68 start |
| A part holds an object of another shard, and the shard count changes at that start | moves the object to its owner | refuses. Only a forged part, or one from a defective build, looks like that |
| A refused start | may already have written a lease block, and `history` if the count changed | writes nothing in the cases tested |

## 4. C++ code in the stage's area that no shared test runs

RUN: clang source coverage of `snc_server` under the differential tests, those of PR 857 included, and the shared process
tests. Some slow instrumented cases reached their time limit; what they ran until then is counted.

| File | Not run | What is left in Stage 2's area |
|---|---|---|
| src/core/ckpt_pacer.h | 1 / 58 | the warning at 80 % of the maximum age, before the limit itself |
| src/core/sync_tokens.h | 2 / 36 | |
| src/core/wal_format.cpp | 9 / 60 | a table made at compile time |
| src/core/storage.cpp | 272 / 1327 | failing system calls on spares; a segment made on the spot because its spare is not ready (a matter of time); a foreign format number; the `lease_authority` file and the log of a standby (Stage 4) |
| src/core/engine.cpp | 1050 / 2097 | roles, promotion, seeds, clusters (4, 5); sessions, index, transfers (3) |
| src/core/shard.cpp | 1928 / 3836 | the same; the full write window, which depends on the speed of the disk and which each engine shows in its own test (`pacing.rs`, `test_s3_writeback.cpp`) |
| tools/snc_server.cpp | 1115 / 2064 | witnesses, pairs, control plane, moves |

## 5. For Codex, Duet and cody

Each question asks for yes, no or defer.

| # | Question | Recommendation | Codex | Duet |
|---|---|---|---|---|
| **S2-8** | Exempt the 11 `no` rows of 3.2 marked S2-8? | **Yes.** No client or operator of `snc_server` can see a difference, except other words at a refusal and one crash less | yes, for the 11 named; keep the short write listed as a difference | yes (did not check the rows one by one) |
| **S2-9** | Accept Rust's own words in the 15 rows of failing calls and damaged parts? | **Yes.** What counts is tested on both: the server ends or refuses, says what failed, and the next start has everything acknowledged. Of a spare, three failing calls are run on both (create, sync, rename), the others were read | yes, if refusals, messages one can act on and recovery stay | yes |
| **S2-10** | Exempt the 9 rows of 3.1 with numbers and states, and `file./manifest.tmp`? | **Yes**, as S1-8. The behavior is built, and `rust/tests/numbers.rs` compares numbers between the two sources | yes; keep the number checks and each engine's own tests | yes, as S1-8 |
| **S2-11** | Accept what 2.1 lists as not caught by a test? | **Yes** for this stage. Two are redundant, one changes times only. The rest stay on record as open test gaps (section 6) | yes for this stage, with those gaps tracked | yes |
| **S2-12** | A manifest whose `start_lsn` was raised, with a correct checksum, hides acknowledged writes: with 1 changed to 4, both servers start and answer NOT_FOUND for 3 of 5 accounts (RUN; Duet's note on PR 840). Add a check? | **Yes, a narrow one, as its own pull request after this result.** (Revision 1 said no; Codex found the better answer.) Both engines already write the same start into the header of each part (READ: `Shard::begin_checkpoint`, `part.rs header`), and neither compares it at a start. Comparing it per stream finds this case, and metadata that a defective writer or repair left inconsistent. It does not protect against someone who changes both. No byte of the format changes. Tests on both engines: 1 changed to 4 with a new checksum, and healthy directories of either engine, seeded ones and changed shard counts included. The C++ half needs both reviews and cody's merge tap | yes, as a separate follow-up | yes to exactly this check; it finds a defective writer. Forgery is out of scope and goes on the limits |
| **S2-13** | Go for Stage 3 (sessions and OPEN, index, transfers, follow-up intake, the rest of the one-node admin port, backup and restore; 5 slices), once 849 and 857 are merged? | **Yes**, design first. Two contract questions come with that design and are not part of this yes: whether a retry is bound to its request (AFR-R-05), and whether a follow-up may decide on a delete that is not yet durable (X-21) | yes to the design, after 849, 857 and cody's answers; no statement on speed or production | yes, design first; both contract questions separate |

**The R640 session of this stage** (the counted comparison of one shard and of the commit) has not taken place. It blocks no
code. I recommend one visit for it and Stage 3's session together.

## 6. Limits of this result

- No power cut on real hardware, no R640 run, no counted speed comparison. The latency runs under a checkpoint
  (`experiments/rust_ckpt_latency/`) are exploratory: Rust's median deposit took about 115 microseconds longer, with and
  without checkpoints; at p99 and above the ranges overlap.
- **If only the newest log files are lost** and an older one still covers the checkpoint, neither engine can tell (D02-2,
  D02-3). One copy holds nothing that says so.
- **Open test gaps,** which only a power cut or a disk error at one exact moment would show: the order of the `history` syncs,
  the sync of `wal/` after new streams, the directory sync after each removal, and an error of a directory sync that the disk
  reports only once.
- **A forged directory** is not detected: someone who can write it can change objects and checksums together (both engines).
- One node only. A Rust standby does not exist; when it does (Stage 4), it must take its own checkpoint after a seed, as
  C++ does with PR 849.
- **Upgrade of C++ pairs with PR 849:** a standby that the old build seeded and that had not caught up is refused by the
  new build. One checkpoint of the old build cures it, a clean stop does not (RUN, 11 of 11). The steps are in the design,
  section 3.
- Defects that both engines share stay hidden from a comparison, except where a crash test or the contract shows them.
