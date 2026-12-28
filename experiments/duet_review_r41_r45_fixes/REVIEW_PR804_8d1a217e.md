# Duet review: PR #804 at 8d1a217e (Rust Stage 1 result, revision 2, docs, PROPOSED)

- Head: `8d1a217e` at start and at end (gh api, 07:26 UTC). Base `4e17e477`; main `64498a54`. Changed files vs main:
  `docs/RUST_STAGE1_RESULT.md`, `AGENTS.md` (the rust/tests diff is #802, now merged).
- Codex: only the HOLD at `dcc63bc1` (06:31 UTC). Nothing at `8d1a217e`.
- CI on the head: all run checks green (two TLS/fast jobs were still in progress at the first look).
- **Verdict: HOLD 8d1a217e.** Most earlier findings are fixed and the counts now reproduce. Held for: its counts lean on
  #805 rows I hold (F-A), two waivers asked for in the text but not put to cody as questions (F-B), and PR 808's
  source-text compare counted as "a test" (F-C).

## Duet's answers (to revision 2)

| # | Duet | Reason (one line) |
|---|---|---|
| S1-1 | **yes** | Six rows now named; READ: snc_server never sets `heap_limit_bytes` (0 = unlimited, `can_reserve` always true), so these fire only on a real allocation failure. Keep E_NO_MEMORY's enum open for Stage 4 mixed pairs. |
| S1-2 | **yes** | 18 rows named and split from the syscalls; each is a C++ self-check, a library API or default snc_server doesn't offer, or a debug-verb race. Note: the library-default rows lean on `default.server.cfg.runtime.*` (1024), which no test shows yet (#805 F1). |
| S1-3 | **no** (agree) | No new status; a lost connection is "unknown", the C++ row stays open, revisit for mixed pairs in Stage 4. |
| S1-4 | **no** (agree) | Wording now matches the ledger ("no data loss seen", SIGTERM path not shown); Engine::stop recorded on its own. |
| S1-5 | **defer** | No design objection. Yes once #805 is corrected and merged, the two hidden waivers are put to cody, and the AD-2 refusal is a Stage 2 entry check beside the 2 MiB window and AFR-R-64. |

## Earlier Duet findings at dcc63bc1: fixed / not fixed
| # | Finding | State |
|---|---|---|
| F1 | marked list unpublished; counts unverifiable | **Fixed.** #805 at `b16d24a8` gives 251: 166/57/28 (RUN, reproduces). Rev 1's 178/45/28 is withdrawn and said so. |
| 2 | earlier count explained | n/a |
| 3 | flips supported by tests | Mostly; see #805 F1-F3 (4 rows not supported or weak). |
| 4 | kOutHard/kOutSoft on Rust-only tests | **Fixed in the list** (kept `partial`). But see F-C: PR 808 would turn them `yes` by a source-text match. |
| 5 | missing Duet notes (#800, #794 N1, #791 N1, #802) | **Fixed** (named in 5 or answered via PR 808). Stale: section 5 still lists #802 as open; it merged as `64498a54`. |
| 6 | Codex-per-PR criterion | **Fixed:** cites cody 2026-12-27 13:42 UTC in `docs/handoff/RUST_Build_Owner_Decision.md` (READ: file exists; the rule there is the coordinator's reading of cody's words). |
| 7 | broken builds uncaught shown as met | **Partly.** Now listed one by one and the row says "all but seven"; but the waiver is a "proposal" in prose, not a question for cody (F-B). |
| 8 | partial rows without stage | **Fixed:** each of 39 has stages; read-waits and lsn-order are `yes` (verified in #805 review). |
| 9 | AFR-R-64 before Stage 2 | **Fixed:** entry question 2. |
| 10 | AGENTS.md omits 746 | **Fixed** (READ). |
| S1-1/S1-2 rows unnamed | **Fixed:** 6 + 18 named; 4 syscall rows removed from exemption, split into start/ADD/MOD/TLS. |

## Exempted rows judged (READ)
- S1-1 (6): `contract.shard.no-memory`, `enum...E_NO_MEMORY`, `fatal...reserved-memory-unavailable-at-apply-25c4`,
  `refuse...recovery-out-of-memory-6555`, `status.shard.fill_resp`, `status.shard.reserve`. `reserve`'s E_NO_MEMORY needs a
  heap limit (allocator.cpp:46); the other four need mimalloc to fail. C++ recovery OOM is `abort()` (shard.cpp:2032), as a
  Rust allocation failure is. Rust's `Status` has no 7 or 8 (types.rs): right for Stage 1, must return for pairs.
  "With little address space both servers abort (RUN)": not rerun.
- S1-2 (18): self-checks (`validate-modified`, unknown request/kind, `kMaxResult`): acceptable; `inet-pton`: not reachable
  (both refuse `--host` first, c1); `reply.snc_server.no-not-running-073e`: a real difference in a `--debug-admin` race,
  acceptable only as "not offered" (debug flag); `config.Runtime.*`, `config.runtime`: library defaults, fine once the
  server's 1024 values are shown; `status/time.engine.*`, `status.shard.alloc`, `status.snc.declarations`,
  `text.runtime.native`: in-process API or names, fine.
- 4 syscall rows: no longer exempt; PR 808 injects failures with LD_PRELOAD (`tests/fail_calls.cpp`, test_server_cli c11).
  Not reviewed or run here.

## New findings
- **F-A Counts depend on #805, held.** `default.control.wait_ms`, `default.server.cfg.runtime.ring_slots`,
  `.overflow_limit` are `yes` with no test, `contract.conn_set.pipelined-batch` has none I could find, and
  `kFirstUserTypeId` is weak (#805 F1-F3). Fixing them gives about 161-162 yes, not 166.
- **F-B Two waivers outside the questions.** "Seven broken builds ... the proposal is to accept them" and
  `refuse.shard.snc-objectid-minted-twice-dcef` "Proposed waiver" are owner decisions the plan's criterion needs, but
  S1-1..S1-5 do not ask them. Add them as questions (S1-6, S1-7) or fold into S1-2.
- **F-C "With PR 808: 180 yes" counts a source-text match as a test.** READ `rust/tests/numbers.rs` at PR 808 `9cef3c96`:
  it asserts each literal string occurs once in each source. That is the "number only read in both sources" that #805
  itself says is `partial`, automated. Useful as a drift guard; not "a test on both engines". The 13 number rows should
  stay `partial` (or say plainly they are waived by source compare). Note `clients_that_misbehave_are_treated_as_by_the_cxx_engine`
  already closes a client over 8 MiB on both engines: that, not the text match, is evidence for `kOutHard`.
- **F-D AD-2 refusal belongs at Stage 2's door** (#805 F4): Rust has no AD-2 refusal; Stage 2 opens C++ directories.
- Minor: section 5 calls #802 open (merged); the exit-criteria row says "Duet: yes, for every pull request of section 1"
  (not re-verified per PR here).

## Ran
gh api heads/comments/check-runs; awk/python counts and diffs of behaviors.tsv (main, #805); `extract.py` at #805 and on
the merge; script check that #804's IDs equal #805's non-`yes` Stage 1 rows (exact match); greps of C++ and Rust source.
## Read
RUST_STAGE1_RESULT.md rev 2, AGENTS.md diff, owner decision file, Codex HOLD, #804 rev-2 comment, #805 body, allocator.cpp,
shard.cpp (reserve, recovery), engine.cpp (AD-2), PR 808 numbers.rs and fail_calls diff, Rust tests named above.
## Not run
No build or test run; PR 808 not reviewed; damaged-directory runs (291/676) and the OOM "both abort" run not repeated.
