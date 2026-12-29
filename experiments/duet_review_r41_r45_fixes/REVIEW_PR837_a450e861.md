# Duet review: PR #837 (Rust Stage 2 slice B, checkpoints) at a450e861

- Head: `a450e8610ae0c2796e29da0b14b4385d9ed90171`. I checked it with gh api at the start and the end, and it was the same both times.
- Codex: APPROVE at a450e861 (issue comment 8173072284, 03:31:48Z). By its own account, Codex checked the predicates and did not rerun the crash suite.
- Previous Duet verdict: HOLD at 1c44d161 on F2.
- **Verdict: APPROVE.** F2 is fixed. I found no refusal of a healthy directory. One test is requested, non-blocking (N1).

## Builds
- C++: full CMake Release build with `-DOPENSSL_ROOT_DIR=/home/user/openssl-3.5.10`, `-j2`.
- Rust: release build of `snc_rs_server` at a450e861.
- Rust built at 1c44d161 for comparison, plus one mutant (N3).
- `cargo test --release` at a450e861: 172 passed, 0 failed (RUN).

## 1. F2 and the cut points (RUN, r2_cuts.py)
Each case: every stream's log cut on a base3 copy (2 shards), then started by both engines. Every 5th run-3 account was read (400 reads).

| Log ends at | Rust a450e861 | C++ |
|---|---|---|
| start-2 | REFUSED | starts, 400/400 |
| start-1 (r1, F2) | REFUSED | starts, 400/400 |
| start | REFUSED | starts, 400/400 |
| maxImg-1 | REFUSED | starts, 400/400 |
| maxImg | starts, 400/400 answered, stops on SIGTERM | starts, 400/400 |

- Both bases gave the same results: C++-written (start 643885/642494, maxImg 644121/642695) and Rust-written (start 577066/576683, maxImg 577112/576708).
- The refusal message, for the C++ base at start-1: `snc storage: WAL records missing from LSN 643885: the checkpoint was taken with the log up to LSN 644121: .../wal/s000`.
- The old r1 symptoms are gone: no reads go unanswered and SIGTERM stops the server.

## 2. Can it refuse a healthy directory? (RUN) No refusals found.
- **k3, random SIGKILL under load** (`--checkpoint-s` 0.03 to 0.1 s, 1, 2 and 4 shards, group commit 50 µs, 2 ms or 20 ms): 60 Rust-written and 60 C++-written directories.
  - Rust started 120 of 120, and C++ started 120 of 120.
  - 0 acknowledged accounts bad (360,000 checked). The two engines agreed on all 120. The rust→C++→rust alternation gave the same results on all 120.
- **k4, strace-injected SIGKILL** at rename, fsync/fdatasync and unlink/rmdir, both writers, 2 shards: 37 directories recovered.
  - Refused: 0. Bad accounts: 0.
  - Coverage is weak. For Rust, 19 of 28 runs died at the injected call. For C++, 1 of 28 did, and most C++ runs never reached K within 6 s. 13 runs died before the first start.
- **t1, torn tails after a checkpoint**: the newest segment was zeroed from 911 offsets (512-byte steps across the last 64 KiB, plus random offsets). In every cut, all the records lost were above every image LSN.
  - a450e861 started 911 of 911, and 1c44d161 started 911 of 911.
  - The directories were 1 Rust 1-shard, 1 C++ 1-shard, 1 Rust 2-shard and 1 C++ 2-shard.
- **Read, not run:**
  - C++ writes a part only after `lsn_local_durable(c.max_lsn)` (shard.cpp DURABLE_WAIT). Recovery sets `last_lsn = 0` (shard.cpp:2040). Slot-state, session and put_image LSNs are all logged in the same stream.
  - Rust finishes a part after `durable(next_lsn-1)` from the end of the walk. Rust refuses a change in shard count. Rule L only removes streams numbered at or above `shards`, and those hold no images.
  - So I found no healthy path where an image LSN is above the durable log. Two exceptions remain, both already documented: the delete case before the start, and the Stage 4 standby.
  - An inference I did not run: C++ with WAL sync turned off, after a power loss, could make Rust refuse. That data was lost anyway.

## 3. The removed wal.rs check (RUN, m2_mutants.py, f1_floor_only.py)
- **N1, the new check removed:** caught by `a_log_that_ends_before_what_the_checkpoint_holds_is_refused` and `a_log_with_segments_gone_is_refused_unless_the_checkpoint_covers_them`. These are the PR's two tests.
- **N2, images ignored:** caught by the first test.
- **N4, `<` in place of `<=`:** caught.
- **N3, the start floor dropped (images only):** NOT CAUGHT.
  - The floor still does real work: f1 hits a case where the floor alone stops a loss.
  - Setup: a checkpoint taken just after 200 deletes, so every image is below start-1. The log is then cut at maxImg+1 (both writers).
  - a450e861 refuses: `missing from LSN 1001 ... up to LSN 1200`.
  - The N3 build starts, and its new creates take LSNs 1001 and up, which are below start 1201. After its own restart, 50 of 100 acknowledged new accounts are missing, and C++ also finds the same 50 missing.
  - 1c44d161's tests did catch the dropped floor (old M5).
- **N1 (note, non-blocking):** add a test case in which no image reaches start-1, for example deletes just before begin.

## 4. Docs (RUN)
- The handoff file is a rewrap only. A word-by-word diff is identical. Nit: the file now has no trailing newline.
- The design doc's change is new text plus a rewrap of the unchanged rest.

## Not run
- The delete cost before the start (long group commit). It is documented, and I did not rerun it.
- dm-log-writes.
- Power-loss cases.
- A strace profile of the C++ syscalls. I stopped my attempt after a 30 s hang.
