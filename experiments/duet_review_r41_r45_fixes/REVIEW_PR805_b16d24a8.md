# Duet review: PR #805 at b16d24a8 (Rust behavior list: the check blocks, Rust column up to PR 794)

- Head: `b16d24a8` at start and at end (gh api, 07:26 UTC). Base `4e17e477`; main is now `64498a54` (#802, #803 merged).
- Codex: no "Codex independent review" comment on #805.
- CI on the head: all run checks green, including `check` (behavior list) and `rust core + differential test`.
- **Verdict: HOLD b16d24a8.** The list is now public, counts reproduce, the check passes and blocks. But at least three
  rows are `yes` against the PR's own rule (a number only read in both sources is `partial`), one `yes` has no test I could
  find, and one refusal row is moved to the wrong stage. Small, mechanical fixes.

## Ran (RUN)
- Counts by awk/python on `rust/parity/behaviors.tsv` at main `64498a54` and at `b16d24a8`:
  main Stage 1 = 298 (79 yes / 57 partial / 162 no); #805 Stage 1 = **251 (166 / 57 / 28)**. Matches #804 rev 2 section 3
  and #805's body. Whole list 2,707 rows: 459 / 213 / 2,035; the stage table in `docs/RUST_BEHAVIOR_LIST.md` matches row for row.
- Diff vs main: 5 rows added (PR 783 rows), none removed; 88 Stage 1 rows flipped to `yes`; 7 rows went `yes`->`partial`
  (`config.wal_segment_bytes`, `default.storage.segment_bytes`, five `print.snc_witness.*`); 47 rows left Stage 1
  (2: 4, 3: 12, 4: 6, 5: 25), none entered. Matches the PR body's list.
- `python3 -I rust/parity/extract.py` at the head: `2707 rows, 0 problems`, exit 0. Same with main's C++ and #805's table
  (merge result): 0 problems. Negative control: deleting a script row -> `2706 rows, 1 problems` naming it.
- Every Stage 1 non-`yes` ID in the file appears in #804's section 3, and no ID there is `yes` or outside Stage 1 (script).

## Findings
1. **F1 `yes` on a number only read (contradicts this PR's rule).**
   - `default.control.wait_ms` (5000): no test measures it; PR 808's `numbers.rs` adds it as a source-text compare, so
     the author treats it as untested too. -> `partial`.
   - `default.server.cfg.runtime.ring_slots` and `.overflow_limit` (1024): set in `worker.rs` (`RING = 1024`, commit
     c0a2b900, no test). `ring.rs full_ring_then_overflow_then_refusal` uses `mesh(2, 4, 3)`, not 1024. Not in PR 808's
     list either. -> `partial` (or a test).
2. **F2 `contract.conn_set.pipelined-batch` -> `yes` without a test I could find.** "Every whole request already read is
   run in one pass before the shard flushes, so the log flush covers a pipelined batch together." `server.rs
   wire_ops_pipelined_and_durable_across_kill` shows pipelining and durability, not one flush per batch; no flush count is
   compared (differential excludes `wal_flush_*`). Name the test or keep `partial`. (Searched conn.rs, server.rs,
   differential.rs, admission.rs; INF that none exists.)
3. **F3 weak: `const.registry.kFirstUserTypeId` -> `yes`.** Equal by reading (`account.rs TYPE_ID = 256`). The behaviour
   it gates (shard.cpp:840, refusing execs on reserved types) is not compared: differential says types 1 and 2 are "Not
   compared". The differential's 255/256/257 are op IDs, not type IDs. Suggest `partial` under the same rule.
4. **F4 `refuse.engine.a-superblock-copy-in-is-missing-4091` (AD-2) moved to Stage 4; it belongs to Stage 2.** READ:
   engine.cpp:1174 refuses any non-fresh, unseeded directory with `lease_hi == 0` and one superblock copy lost, primary or
   standby, so a lost newest copy cannot hide counter history. Rust has no such refusal (grep). For Rust-made directories
   that is harmless (no counter history), but Stage 2 opens C++ directories with Rust, where a C++ counter-history
   directory with its newest copy lost could then take a block. Move to Stage 2 and make it a Stage 2 check. (INF on the
   reachable path; READ on the code.)
5. **F5 audit trail.** The table has no Rust-test column; for the 88 new `yes` rows no file names the test. The `rust`
   column commits (ac5e119e, fffacba3, 22409b3e, 4423ac04) have one-line messages only. Not blocking, but a reviewer must
   rediscover each test. Suggest a `rust_test` note column or a per-row list in the PR body for `yes` flips.
6. Note: `docs/RUST_BEHAVIOR_LIST.md` says the list is "brought up to date at main 4e17e477"; fine, main has moved by tests
   and docs only (extract passes on the merge).

## Spot-check of 32 rows flipped to `yes` (READ; test names exist, assertions read)
Supported:
- durability/order: `contract.shard.read-waits` (shard.rs `a_durable_reply_is_released_only_after_commit`, `u7.rs`),
  `contract.shard.waiters.lsn-order` (differential `waiting_answers_leave_in_log_order_as_in_the_cxx_engine`, both engines,
  order [1,3,2,5,4] covers equal positions in arrival order), `contract.shard.delete.tombstone`
  (`a_delete_shows_only_once_it_is_durable`), `contract.shard.not-found-waits-for-delete`
  (`not_found_on_an_undurable_tombstone_waits_unless_opted_out`), `contract.shard.unknown-op-after-lookup`
  (u7 `errors_after_the_lookup_do_not_reveal_an_undurable_create`, E2), `contract.shard.args-too-long` (u7.rs:81).
- refusals/limits: `contract.shard.admit-before-lookup` (admission.rs "whether it exists or not"),
  `contract.shard.admission.pending-budget` (`only_so_many_requests_are_at_other_shards`),
  `.empty-always-admits` (`a_request_over_the_whole_budget_still_runs_alone`), `config.waiter_budget_bytes` (server.rs:525
  asserts `(32 << 20) / 272`), `contract.conn_set.accept-bound`, `.answer-order-by-completion`,
  `.answers-after-close-dropped` (conn.rs), `const.types.kMaxShards` and the 257-CPU refusal rows (test_server_cli c1).
- leases/start: `contract.engine.start.fresh-lease-block` (test_lease_blocks.py t2, shared), `.id-in-fresh-block`
  (`a_block_holding_an_id_already_in_the_log_is_refused`), `refuse.engine.the-lease-authority-gave-a-block-9ac7`
  (lease_blocks.rs:124), `const.control.kLeaseBlock` and `const.wal_format.kFirstBlockLease` (test_lease_blocks.py:171
  `lo == 2**32 + 65536`, test_server_cli:355 `LEASES TAKE 65536`), `.io-fence-before-read`
  (`a_start_waits_for_an_earlier_processs_io`), `refuse.storage.this-data-directory-was-last-written-9f3a`
  (lease_blocks.rs:72, test_server_cli:276), `const.wal_format.kMaxTerm` and `refuse.engine.the-superblock-s-term-is-not-1cd8`
  (test_server_cli c9 `set_term(2**64-1)` refused, `2**64-2` served), `.uuid-not-supplied` (test_server_cli c2),
  `.wrong-shard-record` (shards.rs `a_lost_or_swapped_stream_is_refused`; words differ, fatal row stays partial).
- sessions-free server: `signal.server.SIGTERM/SIGINT` (test_server_cli c3, passes on Rust per rust_tests.txt),
  `config.Runtime.pin/cpus` (server.rs `the_shard_is_pinned_and_sleeps_when_idle_unless_told_to_spin`),
  `contract.runtime.stop.known-defect` (Rust `it_stops_at_once_with_requests_between_shards_on_their_way`).
Not supported: `default.control.wait_ms`, `default.server.cfg.runtime.ring_slots`, `.overflow_limit` (F1),
`contract.conn_set.pipelined-batch` (F2); weak: `const.registry.kFirstUserTypeId` (F3).

## Moved rows (47): judged
Reasonable: object_id status texts and `E_SHUTTING_DOWN` (engine.cpp:2157, in-process API) to 5; Account op-name texts and
`E_TOO_LARGE` to 3; `--rebind`/standby files to 4. Disagree: AD-2 refusal (F4) should be Stage 2.

## Not run
No cargo/C++ build or test run; I read tests and relied on CI (green on this head). PR 808 not reviewed.
