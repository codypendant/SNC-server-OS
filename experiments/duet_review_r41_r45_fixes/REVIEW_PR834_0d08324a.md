# Duet review: PR 834, Rust Stage 2 slice A (atomic groups, `history`, rule C)

- **Head:** started at `255b9d95` (gh api at the start). At the end `gh api` gave **`0d08324a`** (066e8104 "answer the
  independent review of slice A", plus a merge of main that brought #828, #829, #833 and no C++ engine change). I reviewed
  `255b9d95` in full, then the delta, and re-ran everything below at `0d08324a`. Head rechecked at the end: `0d08324a`.
- **Codex:** no comment on #834 at the end of this review (gh api, issue comments). **No Codex verdict yet.**
- **CI at `0d08324a`:** rust core, dm-log-writes, witness, loom, fast tests green; TLS process tests still running.
  (At `255b9d95` "rust witness against C++" failed; green after the main merge brought #829. INF that it was that flake.)
- **Duet verdict: APPROVE** the slice A code at `0d08324a`. Nothing I ran broke it. Notes below; none blocks. One
  owner question (S2-7) arrived with the new head and has no answer from anyone yet; it is not built here.

## Ran (C++ Release with OpenSSL 3.5.10, full build; Rust release; -j2)

At both heads unless said. All my work was in /tmp/duet834; probes in `probes/`.

1. **The PR's tests.** `SNC_REQUIRE_DIRECT=1 cargo test --release`: 160 pass at `255b9d95`, 161 at `0d08324a`, 0 fail.
   Cross-engine (`SNC_CXX_XENGINE`) 8/8; witness (`SNC_CXX_WITNESS`) 12/12; ring 1/1; differential seeds 1, 2, 3: 11/11
   each (includes `a_dropped_group_is_answered_for_once_by_either_engine`); `--features faults` placement, init_crash,
   server: 19/19. `run_on_engine.py ... test_server_cli.py`: pass; the full list (at `255b9d95`): 8 pass, 47 "not yet", 7
   start no server, rc 0.
2. **Author's `torn_flush.py`** (4.89 MiB C++ flush, plain and forged payloads, 604 images) with C++ and a reader built on
   the head crate (`probes/rdr834_main.rs`): healthy 484 of 484 start, records and hash identical to C++, **torn-tail count
   equal in every image** (the "equal counts" item). Damage: 120 of 120 refused; C++ starts 72 of them short.
3. **Real C++ flush > 2 MiB** (`p1_live_flush.py` with disk noise: three flushes of 4.0 to 4.1 MiB). `p2_head_sweep.py`
   made the 4.05 MiB flush F the one in flight and tore it: **572 healthy images** (260 sector cuts, 60 lost sectors, 130
   lost blocks, 60 random-sector, 60 by 2 MiB write units), **0 refused, 0 lost acknowledged records**, all 583 images
   where both start identical to C++ (records, hash, torn count). Python rule C (Duet's checker) agreed on the 72 it read.
   Damage: P damaged + tear 26 of 30 refused; the 4 that start short have nothing of F left at all (checked: F's bytes all
   zero; stated limit; C++ the same). P damaged, F's frames gone: 30 of 30 refused (C++ 0). Byte behind F's closing block
   with F torn: 5 of 5 refused. Old log bytes behind a torn F: refused. Same results at both heads.
4. **Atomic groups, real C++ writer** (`p7_cxx_groups_kill.py`): C++ server, net_bench with transfers and sessions (one
   shard, so every transfer and session is a group), SIGKILL at a random moment; 6 runs. As killed: Rust = C++ in 6 of 6,
   about 4.0 million grouped records delivered. Every 512-byte cut and every lost block of the last flush: **891 images,
   0 refused, 0 open group delivered, 0 acknowledged loss**, 459 with a dropped group; 93 compared with C++, all equal
   (records, last LSN, torn count, dropped-group LSN).
5. **Crafted groups** (`p9_crafted_groups.py`, both engines): whole group with garbage after it, group cut by damage inside
   a torn flush, the same with a byte behind (Rust refuses, C++ starts until S2-3), group over two whole flushes, group over
   two flushes with the second torn (physical end used: accepted, hole 3), damaged open group in the acknowledged flush
   (refuses). **The new-head loss:** P's closing frame damaged, then a one-block flush: `255b9d95` **started without LSNs 4
   and 5**; `0d08324a` refuses; two-block variant refused at both. With T's opening frame damaged too (two faults) both
   heads start short (stated multi-fault limit).
6. **History file, real servers** (`p8_history.py`, Rust and C++, 2 shards): delete, truncate by 1, truncate to 0, flipped
   ID byte: both start with a new ID and the same message. A directory in its place: both refuse with the same message at
   `0d08324a` (Rust refused silently at `255b9d95`). Reserved bytes 28..31 set with a fixed CRC: both keep the file. Another
   node's file copied in, or an old copy put back after a new ID: **both start silently with that ID**.
7. **Mutants** (`mutants.py`, at `0d08324a`), each against lib, end_of_log, recovery, format_vectors, server, cross_engine:
   no rule C refusal, no second-frame part, only the second-frame part, frame search from the segment start, a cut group
   applied in part, no hole reported, writer splits a group, lost history keeps its ID: **8 of 9 caught**. Not caught:
   **rule C searched from the logical end** (where the dropped group began, its LSNs not counted), i.e. Codex's point
   undone. At `255b9d95` 5 of 6 caught, the same one missed.

## Requested checks

- **(a)** the K-not-C case. Pinned as "and no closing frame of the first": reads 0, a stated limit. The test also removes
  P's first block, so it pins a wider loss than Duet's case. Duet's exact case (P's closing block and F's frames gone, F's
  records intact, P's opening frame kept) I ran on the real flush: Rust and C++ start short. Consistent with the limit.
- **(b)** a byte behind the closing block refuses: tests "a byte behind a torn flush", "the last record, and a byte
  behind", "and a byte behind". RUN as above.
- **(c)** `records_beyond_the_window_are_refused_without_a_frame` is **deleted**, not changed. The PR states what is given
  up (every frame destroyed, records surviving: starts short, as C++). The reused-segment refusal is tested ("a segment
  used before") and the design names rule C for any reuse. Acceptable; no test pins "all frames gone" by itself.
- **Codex:** physical end: implemented (`frames(off)` with `expected` counting the dropped group). **Not pinned by a
  test** (the mutant passes everything). It differs only when a group spans two flushes, which neither writer makes (both
  stop on a flush inside a group: READ, and `a_group_is_logged_whole_before_a_flush`). A crafted log like my G7 would pin
  it. Torn multi-block group with later blocks left: present (`images`, grouped: 200-record group, one block missing).

## Findings

1. **Fixed at the new head, RUN:** the single-block silent loss above. The fix is sound against every healthy image I
   have (1,056 at the new head: 484 + 572), with forged payloads too.
2. **Codex's physical end is unpinned** (mutant). Low: invisible on any log a writer makes. Suggest one crafted test.
3. **A group over two segments is applied in part, both engines** (G1: 4 and 5 dropped, 6 delivered). Neither writer
   makes it (READ: a group stays in one flush, a flush in one segment). Same for both; worth a line in WAL.md.
4. **History: a copied or stale file is accepted silently, both engines.** Nothing binds it to the space. Parity, not new.
5. **S2-7 (*cody*) and AFR-R-66** were added with the new head (padding jump, both engines). Not built here. No answer from
   cody, Codex or Duet; the owner record does not mention it. **Not run by Duet** (`padding_jump.rs` not executed). Needs
   answers before the S2-3 pull request.
6. The design credits "the independent review of PR 834" for finding 1. That was not Duet: this review was not published
   when the fix landed.

## Owner record (`docs/handoff/RUST_Build_Owner_Decision.md`, unchanged since `255b9d95`)

- Cody: 22:55:58 UTC, card "Accept the Stage 2 design, merge PR 827 and start building?", choice "Accept all three, start
  Stage 2" with its text; 22:56:10 UTC, verbatim "Yes on all." to the coordinator's post with the same three items.
- Table: Codex yes S2-1..S2-6; Duet yes S2-1..S2-6; cody **Yes** on S2-1, S2-3, S2-4; "not asked, both agree" on S2-2, S2-5,
  S2-6.
- **Checked:** Codex column matches comment 8165409172; Duet column matches `50c8f1b0` (all yes, nothing deferred); the
  cody rows match the design's *cody* marks. **Source:** cited by time, card wording and verbatim text, but it is a chat
  outside Git with no link or message ID. I could not see it (not in our project timeline). Per cody's 2026-12-16 rule a
  Fable record of his yes counts as his; it is attributed with a source, not without one. Nothing is attributed to cody
  without a source. S2-7 is not in the record.

## Run vs inferred

- **RUN:** every count above.
- **READ:** writers never split a group across flushes or segments; C++ history logic matches Rust's
  (`engine.cpp open_history`, `storage.cpp read_history`).
- **INF:** the 255b9d95 witness CI failure was the #829 flake.

## Not run

- Power loss, dm-log-writes (CI green), the R640
- A Rust server logging groups (no Rust operation does yet)
- `padding_jump.rs` / AFR-R-66
- 4 or more streams
- Standby `append_raw` logs
- Codex's verdict: none yet

## Verdict at 0d08324a (Duet, 2026-12-29 ~01:05 UTC): HOLD for one line only, the same as Codex (comment 8169697492)
rust/tests/end_of_log.rs:102 `assert!(history(&d).0[1] != whole[9] ^ 1)` compares one byte of a freshly drawn ID, so a
correct build fails about 1 run in 256 (READ; not run many times). Replace with a whole-ID comparison against the
damaged file's ID. Everything else approves: rule C's second part refused 0 of 545 healthy out-of-order tears and 342 of
342 damage images (REVIEW_PR834_rulec2_S2-7.md). S2-7: YES with the four conditions there.
#833 merged as 042d7b37 (READ, records not re-checked line by line after merge). #831 merged as fb44d6f4 from 6bcfd845,
whose changed lines are identical to 1a557ef4 (RUN: diff of +/- lines), so the approval carried.
