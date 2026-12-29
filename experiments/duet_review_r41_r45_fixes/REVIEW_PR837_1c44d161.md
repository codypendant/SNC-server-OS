# Duet review: PR #837 "Rust: checkpoints and recovery from them (Stage 2, slice B)"

- Heads: the runs below are at `9895c526` (head at start). At the end gh api showed **`1c44d161`**: e9564b06 (the
  rule N fix for Codex's HOLD) and the merge of main after #834 merged (58f4ebff); in `rust/src` only `space.rs`
  changed. At `1c44d161` re-run: faults `init_crash` and `ckpt_kill` pass (with Codex's row), full `cargo test
  --release` 172 passed 0 failed, and F2's probe (still there).
- Codex: **HOLD** at `9895c526` (comment 8171393252, 02:11:58 UTC), on rule N; static review only. No Codex verdict at
  `1c44d161` yet.
- **Duet: HOLD on F2.** F1 (Codex's rule N case) reproduced at `9895c526` and is fixed at `1c44d161`. Everything else held: 0
  acknowledged accounts lost in 130 kills (65 random, 65 at an injected rename, fsync or unlink), every damaged input refused or recovered (except F2 and the forged N2), both engines agree.

Builds: C++ CMake Release (`-DOPENSSL_ROOT_DIR=/home/user/openssl-3.5.10`, full build, -j2), Rust release and
`--features faults`. Probes: `probes/` beside this file.

## Findings, worst first

### F1 (MEDIUM, RUN; FIXED at 1c44d161): rule N accepts generation 2 without the proof the design asks for (Codex's HOLD)

`space::never_leased` returns true when slot 0 of `superblock.b` is all zero, also when generation 2 is the newest
copy (`second`). Design section 3 asks for a valid generation 1 in slot 1 of `b` in that case. RUN: the PR's
`a_first_start_goes_on_only_if_no_later_generation_can_be_lost` with Codex's extra row
`(4, &[(b, SECOND)], false)` fails: `Shard::open` **starts** (panic at `init_crash.rs:158`, "4
[("superblock.b", 4202496)]"). All other rows pass. Harm needs more than one fault (a lost synced write of generation
2 to `b`, then generation 3 damaged in both files): no acknowledged loss shown (INF). At `1c44d161`
(e9564b06) `never_leased` branches on `second` first, the row is in the test, the design sentence is corrected, and the
test passes (RUN).

### F2 below is the reason for HOLD.

### F2 (MEDIUM, RUN): images newer than the end of the log: Rust starts, then hangs reads and SIGTERM

When a stream's log ends exactly at `start_lsn - 1` (the newest flushes lost, which is S2-5's stated limit), the new
start_lsn-1 check passes, but the images hold objects whose `last_lsn` is above the log's end (the walk ran after
`start_lsn`). Rust then opens the writer at the log end (READ, `shard.rs` `Writer::open(.., end.next_lsn, ..)`), so:

- a GET of such an object waits for a durable LSN that only new writes bring: RUN, `r1_log_ends_at_start.py`.
  Rust-written base at `9895c526`: 1 of 200 sampled accounts got no answer in 3 s. C++-written base at **`1c44d161`**:
  **23 of 200** got no answer, all answered after 200 new deposits to other accounts. C++ on the same damage
  answered all 200 (and lost about 1,000 accounts silently, the known AFR-R-64);
- the shard with such a waiter never settles, so **SIGTERM does not stop the process**: RUN, 3 of 3
  (`d1_*`: "read failed: timed out" and "did not stop within 30 s of SIGTERM", on a Rust-written and on a
  C++-written directory; gdb: main and shard-1 in `Barrier::wait`, shard-0 in `epoll_wait(-1)`);
- new writes take LSNs that image records already carry (READ, INF).

The damage itself is a known, accepted loss (S2-5). But here it is provable: every part waits until the log is
durable up to everything it holds (CC-3, both engines per the PR body), so a log ending below the highest image LSN
proves lost durable records. **Suggest:** refuse when a stream's log ends below the highest LSN its part holds
(extends the start_lsn-1 check; catches part of S2-5 for free), or at least start the writer above it. Test: the
`d1` case "log zeroed from start_lsn, later segments deleted".

### N1 (LOW, RUN): two of the checkpoint's syncs are not pinned by a test

Mutants (`m1_mutants.txt`, full `cargo test --release` plus faults `ckpt_kill`, `init_crash`): **M7 no fsync of a
part: NOT caught.** M4a (no sync of `ckpt/` before the superblock) and M4b (no sync of the part directory before the
manifest) are not caught either, but both look equivalent: `make_dirs` already syncs `ckpt/` when it creates the
directory, and `put` syncs the part directory after the manifest rename (READ). Only a power-cut test would pin M7;
the PR says the same of `init`'s two syncs. No power-cut tool for Rust is in the repo.

### N2 (INFO, RUN): a forged manifest with a valid CRC and a later start_lsn is accepted by both engines

`start_lsn` of stream 0 + 1000 with the CRC recomputed: both engines start; on the C++-written base both lost the
same 12 accounts, on the Rust-written base none (updates carry the whole object). Not damage a fault makes (needs a
new CRC). Same in both engines.

## What was run

| Check | Result |
|---|---|
| `cargo test --release` (SNC_REQUIRE_DIRECT=1) and faults `placement init_crash ckpt_kill server` | 196 passed, 0 failed, 34 ignored |
| ignored: cross_engine 8/8, ring 1/1, ckpt_kill with C++ 1/1, witness 12/12 (SNC_CXX_WITNESS), differential seeds 1-3: 12/12 each | all pass |
| `run_on_engine.py ../build .../snc_rs_server test_server_cli.py`; all | pass; 8 pass, 47 not yet, 7 no server |
| k1: 65 random SIGKILLs under deposits, `--checkpoint-s` 0.02-0.1, 1/2/4 shards, group commit 50 us-20 ms; each kill: Rust and C++ on copies, then C++ and Rust in turn | 195,000 acknowledged accounts checked per engine: 0 lost or out of bounds, 0 refused, engines equal 65/65, alternation equal 65/65 |
| k2: strace `inject=...:signal=SIGKILL:when=K`, K swept: the K-th `rename` (manifest), `fsync` (parts, dirs, superblock), `unlinkat/rmdir` (older checkpoint) | rename 21/21, fsync 21/21, unlink 23/23 killed there (195,000 acknowledged accounts); 0 lost, 0 refused, engines equal 65/65, alternation equal 65/65. A wider sweep (22 runs, 5 reached) the same |
| d1: 40 damage cases on a Rust-written and a C++-written base (2 shards, parts 250-520 KB) | below |
| x1: C++ 2 shards, C++ to 4 and to 1 (epoch 2), Rust writes and checkpoints, C++, Rust; parts up to 1.5 MB | 0 lost; Rust keeps manifest epoch 2; Rust refuses another count (slice D) |
| m1: 10 mutants | 7 caught, M4a/M4b equivalent (READ), **M7 not caught** |
| Codex's rule N row | F1 |

d1 (both bases, same answers unless said): refused by both engines: part header byte, body byte, last byte, part
truncated by 100 and to its header, part deleted, part0 replaced by part1, manifest deleted, manifest byte, objects+1 /
digest / bytes-1 / type name with CRC fixed, a record moved from part 1 to part 0 with every sum fixed (owner check),
a stale manifest of an older checkpoint, checkpoint directory deleted, both superblock files damaged, `superblock.b`
deleted. One superblock file damaged (either slot or both): both start, 0 lost. Log against the checkpoint: segment
holding start_lsn deleted, all segments up to it deleted, it and all later deleted, log zeroed from start_lsn-50,
`wal/s000` deleted: **Rust refuses every one, C++ starts with 986-1,001 accounts lost** (known, S2-3). Zeroed from
exactly start_lsn: F2. Oldest segment deleted below the start: both start, 0 lost (Rust base). Rule L (Rust; C++
refuses all with "WAL stream without a shard"): leftover equal to s001, to an older s001, to s000 (other owner), with
its oldest segment gone, an empty directory: removed, 0 lost; a newer leftover: refused, nothing removed; a gap: refused.

Section-6 check, 551e954e: `RUST_Build_Owner_Decision.md` records Duet's four conditions as we wrote them in
`REVIEW_PR834_rulec2_S2-7.md` (`4a3ef175`): torn tail counted as C++, C++'s shared `SegmentWalk`, shared tests with
both padding_jump cases and another segment's nonce, AFR-R-66 open until both engines. Codex's yes cites comment
8169697492. cody's yes is quoted with UTC times (01:19:49 question, 01:23:05 "Yes, on both.", 01:23:20 "I meant yes to
your question.") but names no thread or message id where he said it; the coordinator's reading (yes to S2-7 with the
conditions) is recorded as its reading. Correct; a link to the message would make it checkable.

## Not run

Real power cut, dm-log-writes or any drop-unsynced-writes image (no Rust tool in the repo; N1). An I/O error at each
checkpoint step outside the PR's own fault test. The C++ side of PR body point 3 (Rust refusing a healthy C++
directory after a late delete): not reproduced here. R640.
