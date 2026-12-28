# Rust Stage 1 result: identity and execution

Status: **PROPOSED, for Codex, Duet and cody.** Revision 2 answers Codex's HOLD (PR 804, comment 8141588160) and Duet's
(`9c59960c`), both at `dcc63bc1`. Every pull request of section 1 is in `main`. Both engines at `44062c33`.
Plan: `RUST_BUILD_PLAN.md` section 4. Labels: RUN, READ, INF.

## 1. What a Rust server does now

`snc_rs_server` runs one node with 1 to 256 shards, on disk or in memory, on the wire protocol, command line, admin port
and data directory of `snc_server`. IDs come only from lease blocks of a named authority (the C++ or the Rust witness).
Not built, and refused by name with exit 3: checkpoints and transfers (Stages 2 and 3), sessions and the index (3),
pairs and TLS (4), clusters (5).

Pull requests: 743, 744, 746, 747, 749, 770 to 777, 784, 791, 794. The witness (740, 755, 756) belongs to Stage 4.

## 2. The exit criteria

| Criterion | State |
|---|---|
| Every behavior of the list has a test on both engines, or an exemption | **not yet**: 251 rows, 161 yes. Every other row is named in section 3 with what it waits for. 24 need cody's exemption (S1-1, S1-2) |
| Coverage shows no unexplained C++ code in the stage's area | RUN on C++ of `2654c61a`, every remainder explained (section 4). C++ changed since then in PR 783 only, in the witness gate of Stage 4 |
| Differential test extended, in CI on fixed and random seeds | yes: 10 tests |
| C++ process tests of the capability pass with Rust | `tests/rust_tests.txt`: 8 cases pass; every other one waits for a named later capability |
| A crash test at each new write step, and broken builds are caught | crash tests: `init_crash.rs`, `crash.rs`, `dm-log-writes`. Broken builds: all but seven are caught, named below the table |
| A stalled client delays nobody | `server.rs`, `conn.rs`, and the same clients against both servers |
| Order, RO-1 to RO-5 | `ring.rs`, `server.rs requests_through_another_shard_keep_their_order` |
| Ring checked by exhaustive interleaving | `rust/loom`, in CI |
| A Rust directory with data opens in C++ at 1, 2 and 4 shards, and no ID repeats | `cxx_serves_a_rust_directory_and_repeats_no_id`, `several_shards_answer_as_the_cxx_engine` |
| A directory with counter history is refused by both | `shard.rs a_directory_without_a_known_authority_is_refused_untouched`, `test_lease_blocks.py` |
| No open ledger row | four are open, and need cody: S1-3 (one) and S1-4 (three) |
| Codex and Duet at each exact head | Duet: yes, for every pull request of section 1; heads that only took in main carry the approval (queue rule 7). Codex: at the stage's end, and before it only for contract, format or wire changes. That is the owner's rule for Rust stages (cody, 2026-12-27 13:42 UTC, in `handoff/RUST_Build_Owner_Decision.md`), and an exception to the plan's wording |

**Broken builds that no test caught.** Seven are left, and the proposal is to accept them:

| PR | Break | Why no test shows it |
|---|---|---|
| 747 | requests run while a flush is written | they are committed in the same turn or the next, with nothing a client can see |
| 749 | the WAL sync left out | only a power cut shows it; that is the job of `dm-log-writes` |
| 749 | one wake-up left out | the answer waits for the next flush to end, which always follows |
| 770 | `woke` left out; no 50 us spin; a flush not counted as work | they cost time only |
| 772 | one of 22, on an earlier version | that queue was replaced; the PR does not say which break it was |

PR 742 named two more. Both now have a test on both engines, in PR 808: `--sb-placement unchecked` reaching the server,
and the eviction of silent admin connections.

**Moved to Stage 2:** opening a C++ directory with Rust. C++ writes a checkpoint at the first start of every directory.

## 3. The behavior list, 251 rows

The list is `rust/parity/behaviors.tsv` of **PR 805 at `a94f6110`**. The counts below come from that file. It gave Stage 1
298 rows at first. 47 moved to the stage that builds them (2: 3, 3: 12, 4: 7, 5: 25); PR 805 names each. They are
names that only the tools and slot moves print, a standby's files, transfers, the index, and one row that needs a pair.

| Rust column | At `a94f6110` | With PR 808 | What they are |
|---|---|---|---|
| `yes` | 161 | 176 | a named test shows it. Revision 1 said 178. Rows whose number was only read in both sources no longer count, nor do rows where an independent reviewer of PR 805 changed the Rust value and every test still passed |
| `partial` | 62 | 51 | 3.1 |
| `no` | 28 | 24 | 3.2 |

PR 808 is open. Its column holds once it is merged and the list's own thread has judged the rows.

### 3.1 The 62 `partial` rows

**15 get their missing test in PR 808.** `contract.control.leases.block-size` (a lease group asked member by member), and
14 rows whose number PR 808 compares in both sources: `const.conn_set.kOutSoft`, `const.conn_set.kOutHard`,
`contract.conn_set.output-soft-limit`, `contract.conn_set.output-hard-limit`, `const.types.kMaxPayload`,
`config.group_commit_us`, `config.io_fence_wait_ms`, `config.pending_budget`, `config.wal_buffer_budget_bytes`,
`config.wal_segment_bytes`, `default.control.wait_ms`, `time.control.take_leases`, `time.storage.io_fence_start`,
`refuse.storage.file-still-locked-after-ms-an-ff03`.

**3 get theirs in the test PR after it,** which is written and passes on both servers: the two ring sizes
`default.server.cfg.runtime.ring_slots` and `default.server.cfg.runtime.overflow_limit`, and
`const.registry.kFirstUserTypeId`.

**4 wait for no later stage.**

| Row | What is missing |
|---|---|
| `status.shard.run_create`, `status.shard.send_request` | only `E_NO_MEMORY` (S1-1) |
| `fatal.conn_set.bind-6bdd` | the words are equal; C++ then aborts (S1-4) |
| `refuse.shard.snc-objectid-minted-twice-dcef` | READ: the same check and words. An ID cannot repeat inside a checked block, so no test reaches it. Proposed waiver |

**40 wait for a later stage.** Stage 1's part is built and tested. The stage named last must turn the row to `yes`; a
stage does not close while a row that names it lacks that stage's part.

| Row | Stage | What that stage adds |
|---|---|---|
| `fatal.engine.record-in-the-wrong-shard-s-e404` | 2 | change of the shard count |
| `contract.account.op-count`, `contract.shard.type-mismatch-after-op`, `contract.shard.validate-refusal-waits`, `status.account.delete_validate`, `status.shard.run_delete` | 3 | transfers, sessions |
| `contract.server.forwarded-flag`, `status.server.on_request` | 3 | OPEN and INDEX |
| `refuse.shard.snc-handler-contract-violated-op-5022` | 3 | operation names |
| `contract.server.topology.any-connection` | 4 | a standby, a fenced node |
| `refuse.engine.the-lease-authority-is-not-the-3d43` | 4 | two of its three places: the `lease_authority` file and a standby |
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

### 3.2 The 28 `no` rows

**6, out of memory (S1-1):** `contract.shard.no-memory`, `enum.types.Status.E_NO_MEMORY`,
`fatal.shard.reserved-memory-unavailable-at-apply-25c4`, `refuse.shard.snc-recovery-out-of-memory-on-6555`,
`status.shard.fill_resp`, `status.shard.reserve`.

**18, cannot happen or not offered (S1-2):**

| Row | Why |
|---|---|
| `fatal.shard.validate-modified-the-object-69d4` | the compiler refuses such a program |
| `refuse.shard.snc-response-for-unknown-request-on-c286`, `refuse.shard.snc-batched-response-for-unknown-request-4067`, `refuse.shard.snc-shard-got-unexpected-message-kind-85c3` | C++'s check that its own messages are well formed. In Rust a message is a typed value; an answer to an unknown address ends the server |
| `const.types.kMaxResult` | checked when a type is registered. Rust's types are fixed in the program, with results up to 200 bytes; one over its own limit ends the server (`server.rs a_broken_operation_ends_the_server`) |
| `fatal.conn_set.inet-pton-c895` | both servers refuse such a `--host` earlier (`test_server_cli.py` c1) |
| `reply.snc_server.no-not-running-073e` | a debug verb's answer while the engine stops; the Rust server ends at the signal |
| `config.runtime`, `config.Runtime.n_shards`, `config.Runtime.ring_slots`, `config.Runtime.overflow_limit` | defaults of the C++ library that `snc_server` replaces with its own; Rust matches the server's |
| `status.engine.wait_lsn`, `time.engine.wait_lsn`, `time.engine.start`, `time.engine.stop` | calls of the C++ library that no client of `snc_server` can make. `Engine::stop` itself is in S1-4 |
| `status.shard.alloc`, `status.snc.declarations`, `text.runtime.native-6f5b` | read from a declaration, or the name of the C++ runtime in its own reports |

**4, a refused system call:** `fatal.conn_set.socket-897d`, `fatal.conn_set.listen-2147`,
`fatal.conn_set.epoll-create1-56e0`, `fatal.conn_set.epoll-ctl-835d`. They are not exemptions any more. PR 808 makes each
call fail under both servers (RUN):

| Call | When | Client | C++ | Rust |
|---|---|---|---|---|
| `socket`, `listen`, `epoll_create1`, `epoll_ctl` ADD | start | never connected | reason, abort | reason, exit 1 |
| `epoll_ctl` ADD (`conn_set.cpp:117`, `conn.rs:256`) | a client connects | loses its connection | reason, abort | reason, exit 1 |
| `epoll_ctl` MOD (`conn_set.cpp:142`, `conn.rs:355`) | a client does not read | loses its connection | reason, abort | reason, abort |
| `epoll_ctl` (`conn_set.cpp:74`) | TLS | | Stage 4 | Stage 4 |

One such failure therefore ends either server for every client, and requests on their way have an unknown outcome. What
is left between the engines is the exit status (S1-4).

### 3.3 Differences found

Going through the rows, and Duet's review of PR 794, found differences that every earlier test had missed. All are
corrected in PR 794, each with a test: a superblock term that C++ refuses, the port used without `--port`, the words when
a port is taken, the order in which a damaged directory and taken ports are judged, and the term in HEALTH and STATUS.
Writing PR 808 found one more: the admin port queued 128 connections where C++ queues 256, so in a burst of 300 a client
waited a second. Corrected there.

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
| tools/admin_loop.h | 175 / 654 | MOVE (Stage 5), TLS, an answer the client does not take (every built answer fits the socket), out of descriptors, stop while a verb runs, trace lines |
| src/core/shard.cpp | 2181 / 3829 | sessions, index, transfers, intake, replication, moves, checkpoints; in Stage 1's part only E_NO_MEMORY and "cannot happen" aborts |
| tools/snc_server.cpp | 1198 / 2046 | witnesses, pairs, control plane, moves, checkpoint loop; values of flags whose capability Rust refuses by name; more than 256 CPUs |

Rust-only tests cover: `--spin` and pinning, out of descriptors (`tests/server.rs`), stop with requests between shards.

## 5. For Codex, Duet and cody

Each question asks for yes, no or defer. The answers of Codex and Duet are those to revision 1.

| # | Question | Recommendation | Codex | Duet |
|---|---|---|---|---|
| **S1-1** | Exempt the 6 out-of-memory rows of 3.2, and that part of `status.shard.run_create` and `send_request`? Only for the heap limit that no flag of `snc_server` sets. With little address space both servers abort (RUN) | **Yes**, until a limit can be set. Building one only for this adds a feature C++ does not offer | yes, rows named | defer: rows not named |
| **S1-2** | Exempt the 18 rows of 3.2 that cannot happen or are not offered? The 4 system calls are no longer part of this | **Yes** | defer: list, split | defer: list, split |
| **S1-3** | AFR-R-25, "ran but could not report" answers `E_NO_MEMORY`. Rust ends instead: the client sees a lost connection. Add a new status? | **No new status.** The row stays open against C++, whose answer reads as "not applied" (AFR-G-08), and comes back in Stage 4 for pairs of both engines. A lost connection means "unknown", never "safe to send again" | no | no |
| **S1-4** | C++ differs from what Rust does in: abort instead of exit 1 (a taken client port, and the refused system calls of 3.2), a busy loop when out of descriptors, and `Engine::stop` that can hang. Correct them in C++ now? | **No.** For `Engine::stop` no data loss was seen, and whether SIGTERM of `snc_server` can reach it is not shown either way; it stays recorded on its own, as an availability defect. The Rust tests that pin the right behavior stay | no | no |
| **S1-5** | Go for Stage 2 (atomic groups, checkpoints, reclaim, change of shard count; 4 slices)? | **Yes**, with the two entry questions below settled first | defer until the evidence is recorded; no objection to the design | defer until the list is published |

**Entry questions of Stage 2,** to settle before its code:

1. C++ writes flushes larger than 2 MiB. Rust's end-of-log window is 2 MiB, so Rust could refuse a C++ directory after a
   crash. Settle it with recovery cases across the engines.
2. AFR-R-64: reclaim removes log files on purpose, so a start must tell a reclaimed file from a lost one. Today neither
   engine notices the loss of the newest one.

**Open, outside the gate:** AFR-R-63 (a client that reads is closed when over 8 MiB of its answers become durable
at once); PRs 802 (two races in Rust tests) and 808 (above); PR 800, which loosened a stall check in a shared HA test of
C++, as Duet noted.

## 6. Limits of this result

- No power cut on real hardware, no R640 run, no counted speed comparison. Exploratory runs on a shared cloud machine
  only.
- One node only. Nothing here says anything about pairs or clusters.
- Defects that both engines share stay hidden from a comparison, except where a crash test or the contract shows them.
