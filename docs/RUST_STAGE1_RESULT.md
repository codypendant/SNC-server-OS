# Rust Stage 1 result: identity and execution

Status: **PROPOSED, for Codex, Duet and cody.** Every pull request below is in `main`. Both engines at `44062c33`.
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
| Every behavior of the list has a test on both engines, or an exemption | 251 rows, section 3: 178 yes. The 28 that say no need cody (S1-1, S1-2); the 45 that say partial are explained there |
| Coverage shows no unexplained C++ code in the stage's area | RUN on C++ of `2654c61a`, every remainder explained (section 4). C++ changed since then in PR 783 only, in the witness gate of Stage 4 |
| Differential test extended, in CI on fixed and random seeds | yes: 10 tests |
| C++ process tests of the capability pass with Rust | `tests/rust_tests.txt`: 8 cases pass; every other one waits for a named later capability |
| A crash test at each new write step, and broken builds are caught | `init_crash.rs`, `crash.rs`, `dm-log-writes`; the breaks that no test caught are named in PRs 742, 747, 749, 770 and 772, with the reason |
| A stalled client delays nobody | `server.rs`, `conn.rs`, and the same clients against both servers |
| Order, RO-1 to RO-5 | `ring.rs`, `server.rs requests_through_another_shard_keep_their_order` |
| Ring checked by exhaustive interleaving | `rust/loom`, in CI |
| A Rust directory with data opens in C++ at 1, 2 and 4 shards, and no ID repeats | `cxx_serves_a_rust_directory_and_repeats_no_id`, `several_shards_answer_as_the_cxx_engine` |
| A directory with counter history is refused by both | `shard.rs a_directory_without_a_known_authority_is_refused_untouched`, `test_lease_blocks.py` |
| No open ledger row | four are open, and need cody: S1-3 (one) and S1-4 (three) |
| Duet at each exact head | yes, for every pull request of section 1. Heads that only took in main carry the approval (queue rule 7) |

**Moved to Stage 2:** opening a C++ directory with Rust. C++ writes a checkpoint at the first start of every directory.

## 3. The behavior list, 251 rows

The list first gave Stage 1 298 rows. 47 of them moved to the stage that builds them: names that only the tools and slot
moves print, a standby's files, transfers, the index, and one row that needs a pair.

| Rust column | Rows | What they are |
|---|---|---|
| `yes` | 178 | built, with the test named in the list |
| `partial` | 45 | Stage 1's part is built. The rest needs sessions, transfers, the index, copies, pairs, moves or clusters, except in six rows, below |
| `no` | 28 | 6 out of memory (S1-1); 18 that cannot happen in Rust or that `snc_server` does not offer, and 4 failing system calls at the start (S1-2) |

The six `partial` rows that wait for no later stage:

| Row | What is missing |
|---|---|
| `contract.control.leases.block-size` | a test with several authority members. It is written, passes on both engines, and is in the next test PR |
| `status.shard.run_create`, `status.shard.send_request` | only `E_NO_MEMORY` (S1-1) |
| `fatal.conn_set.bind` | the words are equal; C++ then aborts (S1-4) |
| `refuse.shard.snc-objectid-minted-twice` | READ: the same check and words. An ID cannot repeat inside a checked block, so no test reaches it |
| `refuse.storage.file-still-locked-after-ms` | the wait and refusal are tested; that both wait 120 s is READ |

Going through the rows, and Duet's review of PR 794, found differences that every earlier test had missed. All are
corrected in PR 794, each with a test: a superblock term that C++ refuses, the port used without `--port`, the words when
a port is taken, the order in which a damaged directory and taken ports are judged, and the term in HEALTH and STATUS.

**Damaged directories (RUN).** Two separate runs gave 291 and 676 damaged directories, single damages and pairs, to both
servers. Rust never started where C++ refused, and in the second run it was checked to change no file on a refused
start. What still differs:

- `wal/` or the directory of a stream is gone: C++ starts without its objects, Rust refuses (AFR-R-64);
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

Each question asks for yes, no or defer.

| # | Question | Recommendation |
|---|---|---|
| **S1-1** | Exempt the 6 out-of-memory rows? No flag of `snc_server` sets the heap limit that gives `E_NO_MEMORY`. With little address space both servers abort (RUN) | **Yes**, until a limit can be set. Building one only for this adds a feature C++ does not offer |
| **S1-2** | Exempt 22 more rows? 18 cannot happen in Rust, or are values and calls of the C++ library that `snc_server` does not offer. 4 are system calls that fail at the start (`socket`, `listen`, `epoll_create1`, `epoll_ctl`): both servers stop and say why, C++ by abort, Rust with exit 1 as D4 asks. RUN for the first and third with few descriptors, READ for the others | **Yes** |
| **S1-3** | AFR-R-25, "ran but could not report" answers `E_NO_MEMORY`. Rust has no such answer: it ends, and the client sees a lost connection, which already means "unknown". Add a new status? | **No new status.** Rust is settled; C++ keeps the recorded defect |
| **S1-4** | Three C++ defects that Rust does not have: abort on a taken client port, a busy loop when out of descriptors, and `Engine::stop` that can hang. Correct them in C++ now? | **No.** They lose no data. Leave them recorded, and keep the Rust tests that pin the right behavior |
| **S1-5** | Go for Stage 2 (atomic groups, checkpoints, reclaim, change of shard count; 4 slices)? | **Yes** |

Open defects of both engines, recorded and not part of the gate: AFR-R-63 (a client that reads is closed when over 8 MiB
of its answers become durable at once) and AFR-R-64 (lost log files go unnoticed).

**Question that Stage 2 must settle first:** C++ writes flushes larger than 2 MiB. Rust's end-of-log window is 2 MiB, so
Rust could refuse a C++ directory after a crash.

## 6. Limits of this result

- No power cut on real hardware, no R640 run, no counted speed comparison. Exploratory runs on a shared cloud machine
  only.
- One node only. Nothing here says anything about pairs or clusters.
- Defects that both engines share stay hidden from a comparison, except where a crash test or the contract shows them.
