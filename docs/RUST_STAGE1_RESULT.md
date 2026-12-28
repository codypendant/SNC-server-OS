# Rust Stage 1 result: identity and execution

Status: **PROPOSED, for Codex, Duet and cody.** Revision 4 answers Codex's HOLD at `556243ce` (PR 804, comment
8162216599) and the point on S1-6 in Duet's approval of that head (`1dce2085`). Every pull request of section 1 is in
`main`. Both engines at `9531eca7`.
Plan: `RUST_BUILD_PLAN.md` section 4. Labels: RUN, READ, INF.

## 1. What a Rust server does now

`snc_rs_server` runs one node with 1 to 256 shards, on disk or in memory, on the wire protocol, command line, admin port
and data directory of `snc_server`. IDs come only from lease blocks of a named authority (the C++ or the Rust witness).
Not built, and refused by name with exit 3: checkpoints and transfers (Stages 2 and 3), sessions and the index (3),
pairs and TLS (4), clusters (5).

Pull requests: 743, 744, 746, 747, 749, 770 to 777, 784, 791, 794; then the corrections and
tests found while the list was judged: 802, 810, 814, 816, 820 and 822. The witness (740, 755, 756) belongs to Stage 4.

## 2. The exit criteria

| Criterion | State |
|---|---|
| Every behavior of the list has a test on both engines, or an exemption | **not yet**: 249 rows, 150 yes. Every other row is named in section 3 with what it waits for. 47 need cody's exemption (S1-1, S1-2, S1-8) and one an accepted test on Rust alone (S1-7) |
| Coverage shows no unexplained C++ code in the stage's area | RUN on C++ of `2654c61a`, every remainder explained (section 4). C++ changed since then in PR 783 only, in the witness gate of Stage 4 |
| Differential test extended, in CI on fixed and random seeds | yes: 10 tests |
| C++ process tests of the capability pass with Rust | `tests/rust_tests.txt`: 8 cases pass; every other one waits for a named later capability |
| A crash test at each new write step, and broken builds are caught | crash tests: `init_crash.rs`, `crash.rs`, `dm-log-writes`. Broken builds: all but nine are caught, named below the table (S1-6) |
| A stalled client delays nobody | `server.rs`, `conn.rs`, and the same clients against both servers |
| Order, RO-1 to RO-5 | `ring.rs`, `server.rs requests_through_another_shard_keep_their_order` |
| Ring checked by exhaustive interleaving | `rust/loom`, in CI |
| A Rust directory with data opens in C++ at 1, 2 and 4 shards, and no ID repeats | `cxx_serves_a_rust_directory_and_repeats_no_id`, `several_shards_answer_as_the_cxx_engine` |
| A directory with counter history is refused by both | `shard.rs a_directory_without_a_known_authority_is_refused_untouched`, `test_lease_blocks.py` |
| No open ledger row | four are open, and need cody: S1-3 (one) and S1-4 (three) |
| Codex and Duet at each exact head | Duet: yes, for every pull request of section 1 but one; heads that only took in main carry the approval (queue rule 7). The exception is PR 810 (tests only): it merged at `4bc25d28` on an independent reviewer's approval (comment 8148217461), under the owner's one-hour rule. Duet's HOLD at that head was not pushed yet; its points were test gaps, and PR 816 answers them. Codex: at the stage's end, and before it only for contract, format or wire changes. That is the owner's rule for Rust stages (cody, 2026-12-27 13:42 UTC, in `handoff/RUST_Build_Owner_Decision.md`), and an exception to the plan's wording |

**Broken builds that no test caught.** Nine are left (S1-6):

| PR | Break | Why no test shows it |
|---|---|---|
| 747 | requests run while a flush is written | they are committed in the same turn or the next, with nothing a client can see |
| 749 | one wake-up left out | the answer waits for the next flush to end, which always follows |
| 770 | `woke` left out; no 50 us spin; a flush not counted as work | they cost time only. A spin 100 times as long is caught since PR 816 |
| 772 | one of 22, on an earlier version | that queue was replaced; the PR does not say which break it was |
| 814 | the stop is looked for after the poll, not before it | it needs an overloaded machine and `--spin`; run by hand, 32 of 48 requests answered, 48 of 48 when right |
| 814 | the group-commit age is kept during a stop | the stop only takes that age longer, as in C++ |
| 814 | the stop does not wait for an admin answer whose shards have replied | a race of microseconds; run by hand with an AUDIT of 400,001 accounts |

**The tenth, PR 749's build without the WAL sync, is caught by the power-cut job** (`rust shard under dm-log-writes`). A
process kill cannot show it, and the earlier control run (`e9733d1`, `rust/README.md`) was made before the sync moved to
its own thread. RUN on 2026-12-28 on one GitHub VM (Actions run 52371910667, workflow at `2ae6c8b0`, branch
`claude/rust-nosync-control`): the same load and check, 20 marks each, volatile write cache, fua 0, engine of `9531eca7`.

| Build | Marks that kept every acknowledged write | What was lost |
|---|---|---|
| intact | 20 of 20 | nothing |
| without `sync_data()` in `Segments::flush` | 0 of 20 | at 9 marks all 3,000 accounts, at 11 marks acknowledged deposits of 447 to 2,777 accounts |

The run shows it through blocks whose allocation is not yet journaled. A log segment written in full beforehand, which
Rust does not make, might not show it this way.

PR 742 named two more. Both now have a test on both engines, in PR 810: `--sb-placement unchecked` reaching the server,
and the eviction of silent admin connections.

**Moved to Stage 2:** opening a C++ directory with Rust. C++ writes a checkpoint at the first start of every directory.

## 3. The behavior list, 249 rows

The list is `rust/parity/behaviors.tsv` in `main`, from PR 805 (`613e8603`), which Duet approved at `1e282452`. The counts
come from that file, and a script compared the IDs below with it: every row that is not `yes` is named here once.

| Rust column | Rows | What they are |
|---|---|---|
| `yes` | 150 | a named test shows it. Revision 2 said 161 and expected 176. Several independent reviewers and Duet then held the list to a stricter rule: a number that was only read in both sources does not count, nor does a row where a wrong Rust passed |
| `partial` | 74 | 3.1 |
| `no` | 25 | 3.2 |

### 3.1 The 74 `partial` rows

| Rows | What closes them |
|---|---|
| 42 | a later stage, named below |
| 2 | measured on both servers by PR 822, after the list was judged: `config.pending_budget`, `config.wal_segment_bytes`. PR 826 turns them to `yes` (152 yes, 72 partial) |
| 22 | cody's answer to S1-8, named below |
| 5 | the refused system calls: `fatal.conn_set.bind-6bdd`, `fatal.conn_set.socket-897d`, `fatal.conn_set.listen-2147`, `fatal.conn_set.epoll-create1-56e0`, `fatal.conn_set.epoll-ctl-835d`. Tested on both servers; the exit status differs (S1-4, table below) |
| 2 | `status.shard.run_create`, `status.shard.send_request`: only `E_NO_MEMORY` is missing (S1-1) |
| 1 | `refuse.shard.snc-objectid-minted-twice-dcef` (S1-7) |

**The 22 rows of S1-8.** The behavior is built. What no test on both servers shows exactly is a number:

| Row | What is shown, and what is not |
|---|---|
| `config.group_commit_us` (50 us), `config.io_fence_wait_ms` (120 s), `config.wal_buffer_budget_bytes` (30 MiB), `const.conn_set.kOutHard` (8 MiB), `time.storage.io_fence_start` (10 ms), `time.control.take_leases` (100 ms) | the limit or wait acts, in tests that set another value or run on Rust alone. The number itself is only compared in the two sources (`rust/tests/numbers.rs`) |
| `const.conn_set.kOutSoft`, `contract.conn_set.output-soft-limit` | both servers stop reading from a client that leaves between 1 and 1.25 MiB unread (c15). Exactly 1 MiB is compared in the sources |
| `default.control.wait_ms`, `contract.control.leases.block-size` | a start gives up after 5 to 10 s without an authority on both servers (c14). The number 5 s is compared in the sources; a Rust with 9 s would pass c14 |
| `default.server.cfg.runtime.ring_slots`, `default.server.cfg.runtime.overflow_limit` | their sum, 2,048, is exact on both servers (c13). 1,024 each is compared in the sources |
| `const.object_id.kLeaseMask` | 2^56 is compared in the sources |
| `const.types.kMaxPayload` | READ: 1 MiB, which no request reaches, as a frame carries 64 KiB |
| `const.registry.kFirstUserTypeId` | the first type is 256. No client can register a type of its own |
| `contract.conn_set.output-hard-limit` | Rust closes the connection past 8 MiB (`conn.rs`). C++ also counts it, in a field that no program prints |
| `enum.registry.OpKind.READ`, `enum.registry.OpKind.MUTATE`, `enum.registry.OpKind.CREATE`, `enum.registry.OpKind.DELETE`, `enum.snc.Durability.DURABLE`, `enum.snc.Durability.APPLIED` | each kind and both durabilities are tested. Their C++ numbers never leave the process |

**The refused system calls** (RUN on both servers, `test_server_cli.py` c4 and c11):

| Call | When | Client | C++ | Rust |
|---|---|---|---|---|
| `bind`, `socket`, `listen`, `epoll_create1`, `epoll_ctl` ADD | start | never connected | reason, abort | reason, exit 1 |
| `epoll_ctl` ADD (`conn_set.cpp:117`) | a client connects | loses its connection | reason, abort | reason, exit 1 |
| `epoll_ctl` MOD (`conn_set.cpp:142`) | a client does not read | loses its connection | reason, abort | reason, abort |
| `epoll_ctl` (`conn_set.cpp:74`) | TLS | | Stage 4 | Stage 4 |

One such failure after the start ends either server for every client, and requests on their way have an unknown outcome.

**42 wait for a later stage.** Stage 1's part is built and tested. The stage named last must turn the row to `yes`; a
stage does not close while a row that names it lacks that stage's part.

| Row | Stage | What that stage adds |
|---|---|---|
| `fatal.engine.record-in-the-wrong-shard-s-e404` | 2 | change of the shard count |
| `contract.shard.create.failed-validate-leaves-nothing` | 3 | the index entry; that no object and no record is left is tested on both servers |
| `contract.account.op-count`, `contract.shard.type-mismatch-after-op`, `contract.shard.validate-refusal-waits`, `status.account.delete_validate`, `status.shard.run_delete` | 3 | transfers, sessions |
| `contract.server.forwarded-flag`, `status.server.on_request` | 3 | OPEN and INDEX |
| `refuse.shard.snc-handler-contract-violated-op-5022` | 3 | operation names |
| `contract.server.topology.any-connection` | 4 | a standby, a fenced node |
| `refuse.engine.the-lease-authority-is-not-the-3d43` | 4 | two of its three places: the `lease_authority` file and a standby |
| `refuse.engine.damaged-lease-authority-file-in-reseed-d213` | 4 | the `lease_authority` file |
| `contract.snc_server.default-shards` | 5 | the group's number from the map |
| `status.shard.execute`, `status.shard.run_exec` | 4, 5 | E_STANDBY and E_STALE, then E_MOVED |
| `flag.server.--leases`, `refuse.engine.no-named-lease-authority-an-snc-781e`, `exit.server.2.snc-server-needs-a-lease-authority-0ccf`, `refuse.snc_server.snc-server-needs-a-lease-authority-0ccf` | 4, 5 | `--witness`, then `--control`, as sources of blocks |
| `exit.server.1.snc-server-not-started-7b38`, `refuse.snc_server.snc-server-not-started-7b38`, `exit.server.2.snc-server-9fb7`, `refuse.snc_server.snc-server-9fb7`, `reply.snc_server.ok-9ce3` | 2 to 5 | the reasons, flags and debug verbs of each stage |
| `guarantee.AFR-G-01` (IDs never reused), `guarantee.AFR-G-02` (leases never issued twice) | 2, 4, 5 | a checkpoint, a promoted or restored copy, a moved slot |
| `guarantee.AFR-G-03` (slot function) | 5 | the cluster map |
| `guarantee.AFR-G-05` (identity checked first) | 3, 4, 5 | session, term, epoch |
| `guarantee.AFR-G-07` (no atomicity across shards), `guarantee.AFR-G-20` (no order promised), `guarantee.AFR-G-57` (versions) | 3 | transfers and their obligations |
| `guarantee.AFR-G-08` (a refusal means not applied) | 3, 4 | sessions; refusals of a standby and a fenced node; S1-3 for mixed pairs |
| `guarantee.AFR-G-11` (achieved class) | 4 | copies |
| `guarantee.AFR-G-13` (an acknowledged write survives) | 2, 4 | checkpoint and reclaim, then the loss of a primary |
| `guarantee.AFR-G-19` (order per origin) | 3, 5 | sequenced requests, then a moved slot |
| `guarantee.AFR-G-27`, `guarantee.AFR-G-28` (what a read may return), `guarantee.AFR-G-59` (use of undurable state) | 3, 4 | transfers, then waiting for the copy and valid authority |
| `guarantee.AFR-G-45` (bounded buffers) | 3, 4 | session state and intake, then the replication stream; AFR-R-63 stays open in both engines |
| `guarantee.AFR-G-46` (no safety from timing) | 4 | leases and failover |
| `guarantee.AFR-G-47` (no turn without a limit) | 2, 3, 5 | checkpoint scan, index, moves |

### 3.2 The 25 `no` rows

**6, out of memory (S1-1):** `contract.shard.no-memory`, `enum.types.Status.E_NO_MEMORY`,
`fatal.shard.reserved-memory-unavailable-at-apply-25c4`, `refuse.shard.snc-recovery-out-of-memory-on-6555`,
`status.shard.fill_resp`, `status.shard.reserve`.

**19, cannot happen or not offered (S1-2):**

| Row | Why |
|---|---|
| `fatal.shard.validate-modified-the-object-69d4` | the compiler refuses such a program |
| `refuse.shard.snc-response-for-unknown-request-on-c286`, `refuse.shard.snc-batched-response-for-unknown-request-4067`, `refuse.shard.snc-shard-got-unexpected-message-kind-85c3` | C++'s check that its own messages are well formed. In Rust a message is a typed value; an answer to an unknown address ends the server |
| `const.types.kMaxResult` | checked when a type is registered. Rust's types are fixed in the program, with results up to 200 bytes; one over its own limit ends the server (`server.rs a_broken_operation_ends_the_server`) |
| `fatal.conn_set.inet-pton-c895` | both servers refuse such a `--host` earlier (`test_server_cli.py` c1) |
| `reply.snc_server.no-not-running-073e` | READ: no request reaches it in C++ either. The admin port opens after the engine has started and stops before it. A request during a stop gets `NO stopping` from both servers (RUN, c12) |
| `config.mint_local`, `config.runtime`, `config.Runtime.n_shards`, `config.Runtime.ring_slots`, `config.Runtime.overflow_limit` | defaults of the C++ library that `snc_server` replaces with its own; Rust matches the server's |
| `status.engine.wait_lsn`, `time.engine.wait_lsn`, `time.engine.start`, `time.engine.stop` | calls of the C++ library that no client of `snc_server` can make. `Engine::stop` itself is in S1-4 |
| `status.shard.alloc`, `status.snc.declarations`, `text.runtime.native-6f5b` | read from a declaration, or the name of the C++ runtime in its own reports |

### 3.3 Differences found

Going through the rows, and Duet's review of PR 794, found differences that every earlier test had missed. All are
corrected in PR 794, each with a test: a superblock term that C++ refuses, the port used without `--port`, the words when
a port is taken, the order in which a damaged directory and taken ports are judged, and the term in HEALTH and STATUS.
Writing PR 810 found one more: the admin port queued 128 connections where C++ queues 256, so in a burst of 300 a client
waited a second. Corrected there.

**The normal stop, found after every Stage 1 pull request was merged.** On SIGTERM `snc_rs_server` ended at once. It lost
APPLIED writes it had answered (5 of 5 runs with a 200 ms group commit) and left durable requests without an answer;
`snc_server` did neither. No write acknowledged as durable was lost. PR 814 corrects it: a stop answers what has arrived,
finishes the running admin request, flushes the log and exits 0, tested on both servers. The hang of C++ (S1-4) is not
copied: no shard ends before every shard has its answers.

**Damaged directories (RUN).** Two separate runs gave 291 and 676 damaged directories, single damages and pairs, to both
servers. Rust never started where C++ refused, and in the second run it was checked to change no file on a refused
start. What still differs:

- `wal/`, `wal/s000` or the directory of another stream that `--shards` asks for is gone: C++ starts without its objects,
  Rust refuses. This is not a complete protection: with `wal/s001` gone and `--shards 1`, both start with fewer objects
  (AFR-R-64). That case belongs in Stage 2's shard-count tests;
- Rust refuses an empty `ckpt/` (Stage 2) and a stray file in a new directory, where C++ starts;
- with two damages at once, sometimes the other one is named first.

## 4. C++ code in the stage's area that no shared test runs

RUN at `2654c61a`: clang source coverage of `snc_server` under the differential test and the shared process tests.

| File | Not run | What is left |
|---|---|---|
| src/net/conn_set.cpp | 16 / 231 | TLS (Stage 4), a failing epoll or socket call, a receive error other than a hang-up, the connection number for sessions |
| src/net/server.cpp | 37 / 181 | cluster map, INDEX, OPEN and sequenced requests (Stages 3 and 5), a debug verb |
| src/native/runtime.cpp | 62 / 465 | io_uring's fallbacks and full submit queue (Rust has no io_uring), `--spin`, more than 64 shards, trace lines, in-process queries, one refusal of a single message on a full ring |
| tools/admin_loop.h | 175 / 654 | MOVE (Stage 5), TLS, an answer the client does not take (every built answer fits the socket), out of descriptors, trace lines |
| src/core/shard.cpp | 2181 / 3829 | sessions, index, transfers, intake, replication, moves, checkpoints; in Stage 1's part only E_NO_MEMORY and "cannot happen" aborts |
| tools/snc_server.cpp | 1198 / 2046 | witnesses, pairs, control plane, moves, checkpoint loop; values of flags whose capability Rust refuses by name; more than 256 CPUs |

Rust-only tests cover: `--spin` and pinning, out of descriptors (`tests/server.rs`), stop with requests between shards.

## 5. For Codex, Duet and cody

Each question asks for yes, no or defer. The answers of Codex and Duet are those to revision 3 (`556243ce`).

| # | Question | Recommendation | Codex | Duet |
|---|---|---|---|---|
| **S1-1** | Exempt the 6 out-of-memory rows of 3.2, and that part of `status.shard.run_create` and `send_request`? Only for the heap limit that no flag of `snc_server` sets. With little address space both servers abort (RUN) | **Yes**, until a limit can be set. Building one only for this adds a feature C++ does not offer | yes, for the heap limit only | yes |
| **S1-2** | Exempt the 19 rows of 3.2 that cannot happen or are not offered? | **Yes** | yes | yes for 18; not given for `config.mint_local` |
| **S1-3** | AFR-R-25, "ran but could not report" answers `E_NO_MEMORY`. Rust ends instead: the client sees a lost connection. Add a new status? | **No new status.** The row stays open against C++, whose answer reads as "not applied" (AFR-G-08), and comes back in Stage 4 for pairs of both engines. A lost connection means "unknown", never "safe to send again" | no | no |
| **S1-4** | C++ differs from what Rust does in: abort instead of exit 1 (a taken client port, and the refused system calls of 3.1), a busy loop when out of descriptors, and a stop that can hang. Must C++ be corrected before Stage 2? | **No**, none is a condition for Rust. The hang is now shown on `snc_server` itself: with 4 shards under cross-shard load, 8 of 12 stops (independent reviewer) and 19 of 24 (Duet) had not ended after 30 s. Killed then, it lost APPLIED writes it had answered, and no durable one (Duet). It is recorded on its own as an availability defect; its C++ correction would be a separate decision, with a stop test that has a time limit | no; track the hang on its own | no |
| **S1-5** | Go for Stage 2 (atomic groups, checkpoints, reclaim, change of shard count; 4 slices)? | **Yes**, with the two entry questions below settled first | yes to planning; before code, S1-6, cody's answers and both entry questions | yes, with both entry questions settled before code |
| **S1-6** | Accept the nine broken builds of section 2 that no test catches? | **Yes.** Each costs time only, needs a race that a shared test does not force reliably, or concerns code since replaced | yes for these nine; deferred the WAL sync, now shown above | yes for these nine; deferred the WAL sync, now shown above |
| **S1-7** | Accept a test on Rust alone for `refuse.shard.snc-objectid-minted-twice-dcef`, the check that no ID is given out twice? | **Yes.** Rust's check is tested with a doctored shard (PR 820). C++ holds the same check with the same words (READ). Inside a checked lease block an ID cannot repeat, so no request makes either server reach it | yes | yes |
| **S1-8** | Exempt the 22 rows of 3.1 whose behavior is built and whose number no test on both servers shows exactly? | **Yes.** `numbers.rs` fails when one of the two sources changes a compared number. Measuring them exactly from outside needs waits of minutes, a slowed disk, or numbers that never leave the process | yes, for the named 22 only | yes |

**Entry questions of Stage 2,** to settle before its code:

1. C++ writes flushes larger than 2 MiB. Rust's end-of-log window is 2 MiB, so Rust could refuse a C++ directory after a
   crash. Settle it with recovery cases across the engines.
2. AFR-R-64: reclaim removes log files on purpose, so a start must tell a reclaimed file from a lost one. Today neither
   engine notices the loss of the newest one.

**Open, outside the gate:** AFR-R-63 (a client that reads is closed when over 8 MiB of its answers become durable
at once); PR 800, which loosened a stall check in a shared HA test of
C++, as Duet noted.

## 6. Limits of this result

- No power cut on real hardware, no R640 run, no counted speed comparison. Exploratory runs on a shared cloud machine
  only.
- One node only. Nothing here says anything about pairs or clusters.
- Defects that both engines share stay hidden from a comparison, except where a crash test or the contract shows them.
