# PR 775 (Rust: a refused start says what C++ says). Verdict: HOLD at 6a352cb6 (one new, undocumented difference that my own F3 led to)

Head: 6a352cb686e4223ff98f3c56336c5e7690c5bc07, checked by gh api at start and end. Codex: no "Codex independent review" comment and no PR review at this head.
Builds: C++ Release at 786's head f853cf5b (C++ src/include/tools identical to 775/777/784 and to main 74b8506d: git diff empty), OpenSSL 3.5.10. Rust release at 6a352cb6, and at the old head 1d588c7f for attribution.

## Ran (counts)
- test_server_cli.py via run_on_engine: pass on Rust (rs775), pass on C++.
- Directory/command-line comparison (probes/probe_dirs.py, same 39 cases as the 1d588c7f run; the old report said 41, the old log has 39 for this set): 31 same, 8 differ. Summary: probes/summary_775_rs775.txt.
- 16 new cases (probes/summary_new_rs775.txt), the same 16 at old head 1d588c7f (summary_new_rsold_1d588c7f.txt) and at 784's head (same results as 775).
- Mutants (test_server_cli on Rust): role read as damaged when a directory: caught. role not followed through a link: caught. no empty-stream check: caught. fence judged after the superblock checks (faithful revert): caught. A cruder mutant (C13 first when both superblock files are deleted, not zeroed): survived (c9 zeroes them; deleting is not covered). Test gap, minor.

## Earlier findings at 1d588c7f, by run
- F1 role is a directory: FIXED (both exit 1, standby refusal).
- F2 role is a symlink: FIXED (both start; also a link outside the directory; a dangling link: both refuse the same).
- F3 extra empty wal/s001: text FIXED on each engine's own base; errno differs (C++ 2, Rust 0), now DOCUMENTED. But see N1: my F3 compared different bases.
- F4 spare.tmp with data: STILL DIFFERS, now DOCUMENTED in rust/README.md.
- F5 errno 17 vs 0 (wal a file or symlink): STILL DIFFERS, now DOCUMENTED ("whatever each engine's last call left").
- F6 unfenced directory with no superblocks: FIXED (both give the fence refusal), also with --io-fence-adopt at 777.
- Documented differences confirmed again: data-dir a file, wal missing, other shard count, lost+found plus junk.

## New findings (run)
- N1 (HOLD): on the same Rust-written directory plus an empty wal/s001 (or s003, or s001 holding only spare.tmp), C++ starts and Rust now aborts "WAL stream without a shard under an unchanged slot map". At 1d588c7f both started (run). C++ raises that message only under a checkpoint manifest (engine.cpp:1450); Rust never writes checkpoints and refuses directories that have them, so on every directory Rust can open, C++ takes the no-manifest path and starts. My F3 compared C++'s own base (with ckpt/) against Rust's own base; that was not like for like, and this fix follows it. Fix: drop the new check, or list it in rust/README.md as "Rust refuses what C++ starts".
- N2 (pre-existing, same at 1d588c7f, not in README): no io_fence plus an unknown entry wal/x: C++ exit 1 with the fence refusal, Rust aborts "unknown entry in WAL directory: x".
- N3 (pre-existing, not in README; Rust starts where C++ refuses): a new directory holding only a damaged io_fence (C++ aborts "damaged io_fence"), and one holding only an empty wal/s000 (C++ exit 1, C13). Rust treats both as an unfinished init. Low risk: no data in either.
- role -> /dev/zero (2 GB address limit): both exit 1 with the standby refusal. Without a limit Rust reads until allocation fails (inferred, not run).

## Read
node.rs role() / fence(), shard.rs recovered() and recover_shards(), against engine.cpp read_role (one 32-byte read) and the recovery path at engine.cpp:1390-1460.

## Not run
clippy at this head alone (ran at 784, which contains it), faults-feature tests, loom, c7.py / dm-log-writes, placement on XFS/btrfs, the 2,800-frame comparison alone (differential ran at 784: 3 seeds, 8/8 each).
