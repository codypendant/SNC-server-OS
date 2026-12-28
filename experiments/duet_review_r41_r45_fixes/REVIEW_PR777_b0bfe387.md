# PR 777 (Rust: --io-fence-adopt). Verdict: APPROVE at b0bfe387 (slice only), with 775's HOLD underneath it

Head: b0bfe387f85e1f91c2d08531f111ae903dbe14ce, checked at start and end. Codex: no verdict comment, no PR review at this head.
Slice read: git diff c677a773 (claude/rust-fast-path) b0bfe387: flags.rs, node.rs fence_wait/write_fence, shard.rs create/recovered, README, test_server_cli c9.

## Ran (counts)
- test_server_cli via run_on_engine: pass on Rust (rs777) and on C++.
- 21 adopt cases (probes/summary_777_rs777.txt): 17 same; 4 differ, all with each engine on its own base (C++'s holds ckpt/ and history): noadopt with no segments, adopt with 2 shards, adopt and noadopt with ckpt files. The same 4 differed at eaefa6b1. In-memory with the flag and adopt / no flag / adopt: both start every time.
- Refused adopt on the same Rust-written directory (probes/adopt_refused_rs777.log): role standby or missing: both exit 1; C++ has written io_fence, Rust has not; after healing role, C++ starts without the flag and Rust refuses for the fence.
- Mutants (test_server_cli on Rust): adopt accepts a damaged io_fence: caught (c9 times out because Rust starts). Flag ignored on an unfenced directory: caught. No adopt message: caught.

## Earlier findings at eaefa6b1, by run
- F1 refused adopt leaves io_fence on C++ only: STILL DIFFERS (run above), now DOCUMENTED in rust/README.md. Rust is the stricter side.
- F2 no test for a damaged record under the flag: FIXED (mutant caught).
- F3 (= 775 F6): FIXED.

## Findings
- None new in this slice. 775's N1 (an empty extra stream on a Rust directory) is in this head too.
- Note: the adopt message is printed on a fresh directory too (create() calls write_fence with the flag); C++ prints it there too (run, adopt-fresh-dir).

## Not run
clippy at this head alone, faults, loom, c7.py, an adopt on a directory with a real pre-fence binary's writes (no such binary built).
