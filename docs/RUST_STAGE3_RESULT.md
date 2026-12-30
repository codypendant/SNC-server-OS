# Rust Stage 3 result: everything one node offers

Status: **PROPOSED, for Codex, Duet and cody.** Both engines at `f453af10`.
Plan: `RUST_BUILD_PLAN.md` section 4. Design: `RUST_STAGE3_DESIGN.md`. Labels: RUN, READ, INF.

## 1. What a Rust server does now

`snc_rs_server` now does what a single C++ node does: client sessions with numbered requests, the email index, transfers
between accounts and shards, the limits on transfers under way, `--rebind-authority`, `SNC_TRACE`, and backup and restore.
**A directory with open sessions and unfinished transfers can go from C++ to Rust and back**, at 1, 2 and 4 shards. The
exception is a directory with a `lease_authority` file, which Rust refuses until Stage 4.

Still refused by name with exit 3: pairs, witnesses and TLS (Stage 4), clusters and slot moves (Stage 5). C++ stays the
default engine (RB-7).

Two rules are new in both engines, by cody's yes: a repeat is bound to its request (S3-1), and a refund waits until the
delete it was decided on is on disk (S3-2). Building Rust also showed two C++ defects in transfers (S3-5, S3-6), which
PR 874 corrects.

Pull requests: 868 and 874 (C++), 869 (sessions), 870 (index), 871 (transfers), 872 (limits), 875 (admin, backup), 877, 881
and 884 (corrections found by comparing, and tests).

## 2. The exit criteria

| Criterion | State |
|---|---|
| Every behavior of the list has a test on both engines, or an exemption | **not yet**: 303 of 473 rows. What is missing in the other 170, and why, is in section 3. Of them 23 are Stage 4 or 5, 42 are S3-7, and the last 105 are S3-10 |
| Coverage shows no unexplained C++ code in the stage's area | RUN, section 4 |
| Differential test extended, in CI on fixed and random seeds | yes: 37 tests, 19 after Stage 2. Sessions, lookups and transfers are among the random requests |
| C++ process tests of the capability pass with Rust | `test_retry_refund.py`, `test_system_objects.py session`, `test_net_bench_rate.py`, `test_net_bench_verify.py`, `test_gauges_admin.py`, `test_transfer_room.py`; `test_server_cli.py` with a new case |
| No numbered request runs twice or is lost | about 170,000 deposits by 6 clients over 16 kills, 4 of the rounds under C++: each made once (PR 869) |
| No transfer is lost or paid twice | 200 kills on 2 and 4 shards, the engines taking turns: 155,442 transfers, each paid once, 6,852 accounts with something open at a start (PR 871). With the tightest limits 120 kills and 73,588 transfers (PR 872). In one process, with every message and every log moved by hand: 348 crashes, 3,539 paid, 623 refunded |
| `dm-log-writes` repeated with sessions and transfers | green in CI at each head: at every write position the replayed device recovers and no money is missing |
| Broken builds are caught | 141 of Rust: 1 not caught, 4 changed nothing (section 2.1) |
| Backup and restore | each engine as writer and restorer (PR 875) |
| No open ledger row | AFR-R-05 and X-21 are closed in both engines |
| Codex and Duet at each exact head | Codex and Duet approved 868, 869, 871 and 874, Duet the other six. Six of the ten were merged at a head that adds only a merge of main to the approved one |

### 2.1 Broken builds that no test caught

| PR | Not caught | Why |
|---|---|---|
| 869, 871, 872 | 4 of 94 changed nothing | the code was not needed and is gone |
| 870 | 1 of 25: a shard that counts itself done at a stop while a lookup is out | an answer is lost only if the last shard finishes between two steps of one turn. I found no test that does not depend on timing. Caught since the pull request of section 3.4 |
| 875 | 0 of 22 | |
| 874 (C++) | 0 of 4 | |

## 3. The behavior list, 473 rows

`rust/parity/behaviors.tsv` as judged with PRs 881 and 884 merged: of 473 rows tagged Stage 3, **303 `yes`, 113 `partial`,
57 `no`**. The whole list: 859, 336 and 1,533 of 2,728. The names of the open rows are in the table; the groups come from
reading both sources and the tests (READ).

| `no` | Group | Why |
|---|---|---|
| 19 | C++ checks the code of its own operations and ends the process | no client can cause it; Rust has a fixed set of operations. **S3-7** |
| 16 | A name for an operation or index, used only for debugging | no place in C++ reads it again. **S3-7** |
| 6 | An inner detail of C++ | the number of an inner index, a poll wait, the arguments of a message inside one server, two lines for answers nobody asked for, a refusal for lack of authority or memory. **S3-7**, except that refusal |
| 2 | A setting only a program that uses the C++ library reaches | the server has no flag for `followup_wal_cap_bytes`. **S3-7** |
| 10 | TLS, clusters, promotion, slot moves | Stages 4 and 5 |
| 4 | A guarantee | `SNC_GUARANTEES.md` says ABSENT or VIOLATED for C++ too |

| `partial` | Group | What is missing |
|---|---|---|
| 27 | A value of the admin answers seen only at 0 or its usual value, or not compared | a test with another value |
| 36 | A time, age or latency | it differs from run to run. Both servers show it, no test compares it |
| 9 | A word of an answer that no test met | the same |
| 13 | A clause on standbys, promotion, fencing or moved slots | Stages 4 and 5; the rest is shown |
| 10 | A limit or wait that is only read, or tested loosely | a run would not notice another value |
| 7 | A guarantee | failover, slot moves, the client library, or a gap C++ has too |
| 5 | Numbers in messages between shards of one server | nobody outside sees them before Stage 5. The transfers they serve are shown |
| 4 | One clause without a test | that an unlogged operation writes no record; two on the audit file; a refund to its own shard at once |
| 2 | A number that differs | section 3.1, `intake_exchanges_live_peak` and `intake_staged_peak` |

### 3.1 Differences between the engines

| Case | C++ | Rust |
|---|---|---|
| Counts of transfers under way | atomics both shards read, with a wake-up flag | travel with the messages on the rings. The limits and their gauges are the same |
| `main_ms` in the answers for the main thread | time of its loop | always 0; it only waits for the stop signal |
| A shard that stood still | before PR 877 Rust took more lookups, deletes and transfers for it than C++ | the same number of refusals (RUN, `refused_repeats_and_lookups_are_counted_as_in_the_cxx_engine`) |
| Slow readers of the admin port | before PR 881 Rust gave 5 s after every partial write, C++ 5 s for the answer | as C++ (RUN, `test_server_cli.py c16`) |
| Spacing of the gauges | at most a fifth of the loop; Rust before PR 881 only every 50 us | as C++ (READ) |
| `intake_exchanges_live_peak`, `intake_staged_peak` | the first is looked at only before the next exchange, so it can stay one behind; the second leaves out a message run on arrival | the highest number there was |
| `--waiter-budget-bytes`, when a lookup asks whether its part for another shard fits | a part of at most 16 bytes counts as nothing | counted as it is (READ). As C++ since the pull request of section 3.4 |
| A directory with a `lease_authority` file | starts | refused until Stage 4 |

Those of Stage 1 and 2 are in their results and in `rust/README.md`.

### 3.2 The 42 rows of S3-7, by name

**19 checks of C++ on its own operations.** An operation that breaks a rule of the engine ends the process. A client
cannot reach them: an unknown code, or one that only a transfer's own messages may use, is answered before any operation
runs (READ, `shard.cpp` 617 to 633), and I found no arguments that make an account operation break a rule (READ). RUN,
`experiments/rust_stage3_ops/any_op.py`: 35,680 requests with every code from 0 to 1100, with fitting and malformed
arguments, get the same status and code from both servers; after 60,000 more in batches of 2,000, with full outboxes,
both still run. Three of the 19 exist only in debug builds of C++ (`an-admitted-op-appended…`, `op-changed-the-length…`,
`op-declared-keeps…`).

`fatal.shard.a-follow-up-emitted-more-than-ef0f`, `fatal.shard.a-follow-up-emitted-to-a-3341`,
`fatal.shard.a-follow-up-was-emitted-to-546e`, `fatal.shard.a-resume-hook-emitted-more-than-2a9b`,
`fatal.shard.an-admitted-op-appended-more-wal-344f`, `fatal.shard.an-op-emitted-more-than-it-e565`,
`fatal.shard.an-op-emitted-more-than-its-53ee`, `fatal.shard.emit-args-too-large-9d15`,
`fatal.shard.emit-from-a-non-mutate-op-4cdf`, `fatal.shard.emit-outside-apply-24b6`,
`fatal.shard.local-from-a-non-mutate-op-e8fb`, `fatal.shard.local-of-a-system-type-44f7`,
`fatal.shard.local-on-a-second-object-7f02`, `fatal.shard.op-changed-the-length-or-index-545d`,
`fatal.shard.op-declared-keeps-index-key-changed-dafb`, `fatal.shard.reserve-emits-above-the-op-s-2490`,
`fatal.shard.reserve-emits-outside-the-validate-of-2875`, `fatal.shard.resize-beyond-reserved-length-ce20`,
`fatal.shard.unlogged-op-emitted-or-used-local-a4e2`

**16 names used only for debugging.**

`text.account.account-create-5f7a`, `text.account.account-delete-c0e0`, `text.account.account-deposit-f4fd`,
`text.account.account-email-7c99`, `text.account.account-get-960d`, `text.account.account-get-balance-dd7d`,
`text.account.account-set-email-c2a1`, `text.account.account-transfer-bca1`, `text.account.account-withdraw-0567`,
`text.account.account-xfer-bounced-3ae9`, `text.account.account-xfer-credit-6e6a`,
`text.account.account-xfer-forget-ba9d`, `text.account.account-xfer-query-dcf7`,
`text.account.account-xfer-settle-975d`, `text.session.system-session-client-id-40be`,
`text.session.system-session-create-ff31`

**2 settings only a program that uses the C++ library reaches.**

`refuse.engine.follow-up-intake-followup-wal-cap-23ed`, `refuse.shard.snc-shard-followup-wal-cap-bytes-d9c3`

**5 inner details of C++.** The number of an inner index, a poll wait, the arguments of a message inside one server, and
two lines for answers nobody asked for.

`const.session.kSessionIndexId`, `default.admin_loop.timeout`, `layout.account.SeqArgs`,
`refuse.shard.snc-index-part-for-unknown-request-5c27`, `refuse.shard.snc-index-response-for-unknown-request-ee4e`

### 3.3 The other 105 rows, for S3-10

Of the 170 open rows 42 are above and 23 belong to Stages 4 and 5. For the rest I propose:

**55 rows accepted as they are.** 36 times and ages, which differ from run to run; the 5 numbers inside messages and the
2 peaks of section 3.1; 11 guarantees that need more than Stage 3 or that C++ does not give either; and
`status.shard.open_session`, whose refusals for lack of authority or memory stay in scope for Stage 4.

`field.snc_server.GAUGES.ckpt_age_ms`, `field.snc_server.GAUGES.ckpt_last_commit_ms`,
`field.snc_server.GAUGES.ckpt_last_ms`, `field.snc_server.GAUGES.ckpt_last_reclaim_ms`,
`field.snc_server.GAUGES.ckpt_last_shards_ms`, `field.snc_server.GAUGES.ckpt_phase_age_ms`,
`field.snc_server.GAUGES.sync_tokens_wait_max_us`, `field.snc_server.GAUGES.wal_flush_age_ms`,
`field.snc_server.HEALTH.ckpt_age_ms`, `field.snc_server.HEALTH.ckpt_last_ms`, `field.snc_server.HEALTH.main_ms`,
`gauge.ckpt_last_drain_us`, `gauge.ckpt_last_durable_wait_us`, `gauge.ckpt_last_snapshot_us`,
`gauge.ckpt_last_sync_us`, `gauge.ckpt_last_total_us`, `gauge.ckpt_last_walk_us`, `gauge.ckpt_phase_since_ns`,
`gauge.ckpt_started_ns`, `gauge.ckpt_step_max_ns`, `gauge.ckpt_token_wait_ewma_us`, `gauge.ckpt_token_wait_last_us`,
`gauge.ckpt_token_wait_max_us`, `gauge.ckpt_token_wait_since_ns`, `gauge.ckpt_wal_baseline_us`,
`gauge.ckpt_write_lat_ewma_us`, `gauge.ckpt_write_lat_ge100ms`, `gauge.ckpt_write_lat_last_us`,
`gauge.ckpt_write_lat_lt100ms`, `gauge.ckpt_write_lat_lt10ms`, `gauge.ckpt_write_lat_lt1ms`,
`gauge.ckpt_write_lat_max_us`, `gauge.published_ns`, `gauge.wal_flush_ewma_us`, `gauge.wal_flush_max_us`,
`gauge.wal_flush_since_ns`

`enum.account.codes.kSettleOk`, `enum.account.codes.kSettleRefused`, `enum.account.codes.kSettleRetry`,
`layout.account.CreditArgs`, `layout.account.SettleArgs`, `gauge.intake_exchanges_live_peak`,
`gauge.intake_staged_peak`

`guarantee.AFR-G-09`, `guarantee.AFR-G-21`, `guarantee.AFR-G-24`, `guarantee.AFR-G-25`, `guarantee.AFR-G-29`,
`guarantee.AFR-G-60`, `guarantee.AFR-G-65`, `guarantee.AFR-G-44`, `guarantee.AFR-G-52`, `guarantee.AFR-G-53`,
`guarantee.AFR-G-54`

**50 rows closed by one more pull request, before any code of Stage 4 lands.** Each gets a test on both servers, or its
reason by name if no test can show it. The same pull request looks once more for a test of the broken build of #870 that
none catches (section 2.1), and makes Rust weigh a lookup's small part as C++ does (section 3.1).

`field.snc_server.GAUGES.ckpt_phase_name`, `field.snc_server.GAUGES.consistent`,
`field.snc_server.GAUGES.wal_replay_records`, `field.snc_server.HEALTH.adm_accept_fail`,
`field.snc_server.HEALTH.adm_out`, `field.snc_server.HEALTH.adm_write_failed`,
`field.snc_server.HEALTH.ckpt_slow_phase`, `field.snc_server.HEALTH.ckpt_sync_writes`,
`field.snc_server.RESOURCES.emits_held`, `field.snc_server.RESOURCES.heap_live`, `field.snc_server.RESOURCES.hwm_kb`,
`field.snc_server.RESOURCES.rss_kb`, `field.snc_server.RESOURCES.wal_unacked`, `field.snc_server.STATUS.leases`,
`gauge.ckpt_catchup_steps`, `gauge.ckpt_final_pending`, `gauge.ckpt_sync_writes`, `gauge.ckpt_sync_writes_total`,
`gauge.ckpt_walk_budget_ns`, `gauge.ckpt_window_full`, `gauge.index_pending`, `gauge.intake_resume_coalesced`,
`gauge.intake_resume_owed`, `gauge.intake_resume_restarts`, `gauge.intake_window_waits`, `gauge.wal_flushes`,
`reply.snc_server.audit-da1d`, `reply.snc_server.no-cannot-write-b34b`, `reply.snc_server.no-unknown-request-e8df`,
`text.shard.durable-wait-bbe8`, `text.shard.snapshot-e940`, `text.snc_server.dsync-legacy-776d`,
`text.snc_server.no-unknown-request-e8df`, `text.snc_server.proc-self-status-3d71`, `text.snc_server.vmhwm-4702`,
`text.snc_server.vmrss-4cc1`, `config.followup_wal_cap_bytes`, `config.session_ttl_s`, `const.admin_loop.kWriteMs`,
`const.gauges.kPublishNs`, `const.session.kSessionCreateOp`, `const.snc.kMaxEmitArgs`,
`contract.shard.gauges.publish-interval`, `default.server.admin_port`, `time.admin_loop.run`, `time.gauges.read`,
`contract.shard.refund-waits-for-delete`, `contract.shard.unlogged-op`, `contract.snc_server.audit.file`,
`file..audit-`

### 3.4 What became of the 50

**31 have a test that runs on both servers** (`test_server_cli.py` c16, c17 and c18, `test_retry_refund.py` own, and the
tests of `rust/tests/`). Rust now weighs a lookup's small part as C++ does, and
`a_stop_answers_a_lookup_that_waits_for_another_shard` catches the broken build of #870.

**No Stage 3 test on both servers can show the other 19.** Each needs cody's yes, or waits for its stage:

| Rows | Why |
|---|---|
| `field.snc_server.RESOURCES.wal_unacked`, `reply.snc_server.no-unknown-request-e8df`, `text.snc_server.no-unknown-request-e8df` | need a standby or a witness: Stage 4 |
| `field.snc_server.RESOURCES.emits_held`, `gauge.intake_resume_owed`, `gauge.intake_resume_coalesced`, `gauge.intake_resume_restarts` | need a link to another node: Stage 5 |
| `field.snc_server.HEALTH.ckpt_sync_writes`, `gauge.ckpt_sync_writes`, `gauge.ckpt_sync_writes_total` | count the checkpoint writes that C++ makes in place when it cannot hand them to io_uring. Rust has no such second way and shows 0 |
| `text.shard.snapshot-e940` | the phase begins and ends within one turn of the shard, before anything is published |
| `text.snc_server.dsync-legacy-776d` | the old way of syncing, which Rust does not take over (RB-4) |
| `config.followup_wal_cap_bytes`, `const.snc.kMaxEmitArgs` | only a program that uses the C++ library reaches them, as in S3-7 |
| `const.session.kSessionCreateOp` | the number is never on the wire or on disk |
| `const.gauges.kPublishNs`, `contract.shard.gauges.publish-interval`, `time.gauges.read` | waits of 50 to 100 us inside the process; a client sees only the result |
| `time.admin_loop.run` | two waits of 10 ms. The one after a failed accept has a test (c17); the other follows a failed `poll`, which Rust does not call |

## 4. C++ code in the stage's area that no shared test runs

RUN: clang source coverage of the `snc_server` of PR 874 under the differential, rebind and cross-engine tests and 13
shared process tests.

| File | Not run | After Stage 2 | What is left in Stage 3's area |
|---|---|---|---|
| src/types/account.cpp, src/core/session.cpp | 0 / 394 | | nothing |
| src/core/followup_board.h | 0 / 17 | | nothing |
| src/net/server.cpp | 22 / 181 | | the cluster map; a hook of the tests |
| src/net/conn_set.cpp | 8 / 231 | | TLS |
| src/core/shard.cpp | 1471 / 3852 | 1928 / 3836 | standby, links between nodes and slot moves; checks that stop the process; out of memory. A lookup, or a repeat, that must wait for the shard's own log: on this machine the C++ server writes it at once. Rust's own tests hold the log (`index.rs`, `sessions.rs`) |
| src/core/engine.cpp | 1007 / 2097 | 1050 / 2097 | roles, promotion, seeds, clusters; calls only a program that uses the C++ library can make |
| tools/admin_loop.h | 155 / 654 | | failing sockets; lines written by `SNC_TRACE`; kept connections that break off (Stage 4 uses them) |

## 5. For Codex, Duet and cody

Each question asks for yes, no or defer.

| # | Question | Recommendation |
|---|---|---|
| **S3-7** | Exempt the 42 rows named in section 3.2 that are only C++'s inner checks, names and details, or that only a program using the C++ library can reach? | **Yes**, as S1-8 and S2-8, for a server on its own. It decides nothing about messages between nodes (Stage 5) |
| **S3-8** | Accept the differences of 3.1? | **Yes.** None changes an answer about data. The one on `--waiter-budget-bytes` can change who is refused near that limit, and goes away with S3-10 |
| **S3-9** *cody* | Go for the design of Stage 4 (pairs, witnesses, promotion, TLS)? Design only | **Yes.** It will bring one question of its own: which TLS library Rust uses (RB-6). No code that needs it starts before that answer |
| **S3-10** *cody* | Accept Stage 3 as section 3.3 says: 55 rows as they are, and 50 closed by one more pull request before any code of Stage 4 lands? | **Yes.** The 50 are missing tests, not known differences. That pull request can be written while the design is reviewed |

**R640.** One visit for Stages 1 to 3 together is still my recommendation. It blocks no code and is not part of these questions.

## 6. Limits of this result

- No power cut on real hardware, no R640 run, no counted comparison of speed. The runs in the pull requests are for
  orientation only, on a shared 4-core machine: the index about as fast as C++, a load of half transfers about 15 to 20 %
  slower.
- One node only. Sessions and transfers across a failover are Stage 4, transfers between nodes Stage 5.
- A session's number protects a client from its own repeats, not from someone who knows the session's ID (AFR-D-07).
- Defects that both engines share stay hidden from a comparison, except where a crash test or the contract shows them.
