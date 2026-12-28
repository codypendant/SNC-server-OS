# Duet review: PR #804 at dcc63bc1 (Rust Stage 1 result, docs, PROPOSED)

- Head: `dcc63bc1` at start and at end (gh api). Base `44062c33` = main.
- Codex: no "Codex independent review" comment on #804 at the time of this review.
- CI on the head: `rust core + differential test` **failed** (`server.rs a_write_waits_for_the_group_commit_time`, 834 ms); cody's comment and open PR #802 trace it to a test race after #794. Main `44062c33` itself is green on the Rust checks.
- **Verdict on the document: HOLD dcc63bc1.** The text is mostly accurate where it can be checked, but its central numbers and both exemption questions rest on a file nobody can read.

## Duet's answers

| # | Duet | Reason (one line) |
|---|---|---|
| S1-1 | **defer** | Yes in principle (no snc_server flag sets a heap limit; READ), but the 6 rows are not named anywhere; main has at least 8 candidate OOM rows, so which 6 is unknown. |
| S1-2 | **defer** | The 4 start-up syscall rows: yes in principle, but C++ SIGABRT vs Rust exit 1 is a visible difference and belongs beside S1-4, not under "cannot happen". The other 18 are not named by row ID. |
| S1-3 | **no** (agree) | Rust's lost connection already reads as "unknown"; but the ledger row stays open against C++ (its E_NO_MEMORY reads as "not applied", AFR-G-08), and must be revisited for mixed pairs in Stage 4. |
| S1-4 | **no** (agree) | None is a data-loss path as far as shown; but "they lose no data" is INF for `Engine::stop` (plan §5: "no data loss seen", SIGTERM "not shown either way") and the doc should say so. |
| S1-5 | **defer** | Yes once the marked list is published and the counts reproduce, #802 lands (CI red now), and Stage 2's first questions include AFR-R-64 next to the 2 MiB window. |

## Findings

1. **F1 (blocking) Section 3 cannot be checked.** No open PR, and no branch on origin (scanned every `claude/*` branch whose behaviors.tsv differs from main), holds a list with 251 Stage 1 rows. Main `44062c33` (RUN, awk on `rust/parity/behaviors.tsv`): Stage 1 = **298 rows: yes 79, partial 57, no 162**. The doc says 251: 178 / 45 / 28. So 47 rows moved stage and ~99 rows flipped to `yes` (net) on unpublished evidence. cody is asked to exempt 28 rows that are not listed by ID in the doc or anywhere public. Fix: list the 28 (and the 47 moved) by row ID in the doc, or open the list PR first.
2. **Earlier Duet count explained.** Duet's 66/49/183 was on #791 at `6321aed1`. #791's final head `44c91767` and main both read 79/57/162 (RUN: identical stage/rust columns), so the 13 yes, 8 partial, -21 no came from #791's later revisions/#790, not from the marked list.
3. **Spot-check of rows that main still marks `no` but Rust now tests** (READ, test names on main): output-hard-limit → `conn.rs answers_owed_past_the_hard_bound_close_the_client`; output-soft-limit → `conn.rs a_client_that_does_not_read_is_held_back`, `server.rs a_client_that_does_not_read_delays_nobody`; accept-bound → `conn.rs a_poll_accepts_sixteen_and_leaves_the_rest_to_the_next`; answer-order-by-completion → `conn.rs answers_go_out_in_the_order_they_are_ready`; pending-budget → `server.rs only_so_many_requests_are_at_other_shards`; empty-always-admits → `admission.rs a_request_over_the_whole_budget_still_runs_alone`; io-fence-before-read → `lease_blocks.rs a_start_waits_for_an_earlier_processs_io`; id-in-fresh-block → `lease_blocks.rs a_block_holding_an_id_already_in_the_log_is_refused`; block-below → `a_block_below_the_last_one_taken_is_refused`; fresh-lease-block → `shard.rs every_open_reserves_a_new_lease`; forwarded-flag → `differential.rs` (asserts RESP_FORWARDED); superblock term → shared `test_server_cli.py c9` (`set_term`); 257-CPU refusal and `--space-uuid` N1 → `test_server_cli.py`; result over max → `server.rs a_broken_operation_ends_the_server`; flags → `cli.rs every_cxx_flag_is_built_or_refused_by_name`, `server.rs the_admission_flags_reach_the_shard`; counter-history refusal → `src/shard.rs a_directory_without_a_known_authority_is_refused_untouched`. So many flips are supported; whether the marked file names these tests is unverified (F1).
4. **kOutSoft/kOutHard caution (Duet #791 N1):** the Rust tests use the crate's own `OUT_HARD`/`OUT_SOFT`; no shared test pins 1 MiB / 8 MiB against C++. If the marked list sets `const.conn_set.kOutHard/kOutSoft` or the two limit contracts to `yes` on Rust-only tests, that is not "a test on both engines".
5. **Earlier Duet notes not named in the doc:** AFR-R-63 and AFR-R-64 are named (good). Not named: #800's weakened stall check (#800 still open), #794 N1 (no test pins role before N2), #791 N1 (1 MiB/8 MiB not pinned by the shared test), and open #802 (two Rust test races, CI red on this PR).
6. **Exit criterion "Codex and Duet approve each PR at its exact head"** (plan §4): the doc's row says only "Duet … yes". The PR body says the owner decided Duet-only for Rust stages; the doc should cite that decision as an accepted exception, not silently drop Codex.
7. **"A deliberately broken build fails that test"**: the doc lists breaks that *no* test caught (PRs 742, 747, 749, 770, 772) under a criterion shown as met. That is a gap needing a named waiver or a test, not a pass.
8. **Partial rows lack a destination per row.** 39 of 45 are lumped as "sessions, transfers, the index, copies, pairs, moves or clusters". Safety-relevant partials on main that need a named stage: AFR-G-02 (leases never twice), AFR-G-08 (refusal = not applied, tied to S1-3), AFR-G-13 (acked write survives), AFR-G-19 (per-origin FIFO, AFR-R-04), AFR-G-27/28 and `contract.shard.read-waits` (read durability, AFR-R-09..11), AFR-G-45 (bounded buffers), `contract.shard.waiters.lsn-order`.
9. **AFR-R-64 before Stage 2 (INF):** Stage 2 builds WAL reclaim, which removes segments on purpose; a lost newest segment already goes unnoticed in both engines (#796: up to 80 acked objects lost, HEALTH normal). Telling reclaimed from lost should be a Stage 2 entry question beside the 2 MiB window.
10. Minor: AGENTS.md entry's PR list omits 746, which section 1 lists. Section 2 counts an unpublished test (`leases.block-size`, "in the next test PR").

## Exemption candidates (from main, since the doc lists none)
- OOM: `contract.shard.no-memory`, `enum…E_NO_MEMORY`, `text…e-no-memory`, `refuse.shard…out-of-memory-for-a-slot-state`, `refuse.shard…recovery-out-of-memory`, `fatal.shard.reserved-memory-unavailable-at-apply`, `status.shard.fill_resp`, `status.shard.reserve` (8 candidates for "6").
- Syscalls: `fatal.conn_set.socket/listen/epoll-create1/epoll-ctl` — fine to exempt with the exit-status difference recorded. `fatal.conn_set.inet-pton`: not reachable from snc_server (both validate `--host` first; READ) — acceptable as "not offered".
- Cannot-happen candidates (handler contract, op changed length, validate modified object, resize beyond reserved, unknown-request responses, unexpected message kind): plausible for built-in Account ops, but unnamed.

## Ran
- `gh api` head/CI/comments/PR lists; awk counts of behaviors.tsv on main, #791 head, and every changed `claude/*` branch; python diff of #791 vs main; grep of Rust test names on main.

## Read
- docs/RUST_STAGE1_RESULT.md and AGENTS.md diff; RUST_BUILD_PLAN.md §4–5; #794 test diff; #796, #802 bodies; Duet reviews of 791, 794, 800, STAGE1_ROWS_PR791.

## Not run
- No build or test run (the load-bearing claim, the marked list, is not available to run). The doc's damaged-directory runs (291/676), coverage, and `rust_tests.txt` 8 passes (count matches the file: READ) were not rerun.
