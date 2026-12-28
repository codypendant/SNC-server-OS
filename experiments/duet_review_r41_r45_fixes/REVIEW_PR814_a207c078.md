# Duet review of PR #814 at a207c07890eeae44664dcf481669181555656b4d

PR #814: "Rust: a stop answers what was taken in and flushes the log; a refused --space-uuid makes no directory". It is stacked on #810 (4bc25d28, Duet HOLD). This review covers only its own slice: `git diff origin/pr810 origin/pr814`, commits fc4af6ae and a207c078, 7 files.
The head was a207c078 both when the review started and when it ended (gh api).

**Codex and other reviewers:** when the review ended, #814 had 0 issue comments, 0 reviews and 0 review comments. Codex has not given a verdict.

## Verdict: HOLD (small), at a207c078

On every run, the stop and the --space-uuid change do what the PR says. One claimed behaviour has no test: the 64-turn cap, described as "so that clients that never pause cannot hold up the stop". When I took the cap out (mutant M7), the whole suite still passed. My own probe hung 3 of 3 times with M7 and exited in 17-117 ms at head.

What would turn this into APPROVE:
1. Add a test that fails without the cap. For example: 16 clients that never pause, SIGTERM, and the server must exit within a few seconds (my `probes/blast.py` does this).
2. Optional: the ledger row still says "`snc_server` on SIGTERM not shown either way". It has now been shown (see C++ below), and the row could record that.

The #810 HOLD applies to the stack whatever happens here.

## Ran (Release builds, -j2, OpenSSL 3.5.10, lease authority = C++ snc_witness)

- **Rust suite:** `cargo test --release` plus `--features faults` (placement, init_crash, server): 168 passed, 0 failed.
- **Ignored tests:**
  - cross_engine: 6 passed, and 1 more with the ring filter.
  - ring: 1 passed.
  - differential, seeds 1, 2 and 3: 10 passed each.
- **test_server_cli.py:** passes on C++ and on Rust, including c12 and the new c2 assertion.
- **Stop under load on Rust** (`probes/stop_load.py`): 12 clients, half of them cross-shard, pipelined APPLIED and DURABLE deposits plus reads, signal at a random time between 0.3 and 1.5 s. Variants: SIGTERM, SIGINT, group commit 0 and 200 ms, fdatasync slowed by 80 ms, pwrite slowed by 50 ms, a second SIGTERM, and a client that never reads. That is 42 runs:
  - all 42 exited 0, in 2-214 ms;
  - 0 answered writes missing after restart;
  - 0 writes that ran but went unanswered;
  - unanswered requests: none of them ran.
- **Stop while fdatasync never returns (Rust):** the stop hung (2 of 2), and the second SIGTERM did nothing; it needed SIGKILL. The PR states this limit. Note that no signal can force the stop.
- **C++ under the same load:** 19 of 24 runs were still running more than 30 s after SIGTERM or SIGINT. Some connections went on being served and others went quiet. The killed runs lost APPLIED answered writes. No DURABLE answered write was lost.
- **Never-pausing reads on a single shard (`probes/blast.py`):** C++ exited 2 of 2, in about 22 ms.
- **--space-uuid** (`probes/uuid_refuse.py`, 17 cases per engine): neither engine created any file or directory in any case. Exit codes match: 2 for a bad format, 1 for N1.
  - The messages differ in two cases, with the same exit code: a directory holding a stray file (Rust: C13, C++: N1), and a --data-dir that is a file.
  - Both engines ignore a --space-uuid that does not match an existing directory, and start. This predates the PR and is outside its slice.

**Mutants**
- M1 (no final commit): caught by c12.
- M2 (no stop flush at all): caught by c12.
- M3 (park before the waiting answers are sent): caught by c12.
- M4 (no waiting for peer shards): caught by `it_stops` 2 of 3 times.
- M5 (directory created before the check): caught by c1/c2.
- M6 (old exit at once): caught by c12 and by my probe.
- M7 (no 64-turn cap): **survives**.

## Read

worker.rs: `Stop`, the settled counter and the barrier. I traced the invariant: `pending` grows only from client frames, which closing stops, so the sum of `pending` reaching 0 means nothing is still on its way between shards. I also read conns.rs (closing) and the main flow.

## Inferred, not shown

- That a close with unread input could send a reset and drop answers already written. I did not see it: 0 ran-but-unanswered in 42 runs.
- That C++ uses no libc fdatasync for its log. Its exits were not slowed by the preload.

## Not run

- run_on_engine.py (the shared Python tests on Rust).
- clippy and fmt.
- The placement tests on XFS and btrfs mounts.
- dm-log-writes.

A disk-full incident: my C++ runs that hung filled /tmp. I stopped them and removed their directories. Nothing outside /tmp/duet814 was touched.
