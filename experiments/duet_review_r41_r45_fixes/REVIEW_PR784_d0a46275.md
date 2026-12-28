# Duet review: PR #784 at d0a46275 (claude/rust-first-block; stack 775 -> 776 -> 777 -> 784)

Head checked with gh api at start and end: d0a4627580582bb2ddfd16ffee67f8ebdb3e76e5 (unchanged). 775 c43335d3, 776 ba88705f, 777 7d4e081a unchanged.
Codex: no "Codex independent review at" comment on #784 as of 2026-12-28 ~02:10 UTC.

## Verdict: APPROVE d0a46275 (with note N1, a test gap that does not block)

## Ran (all run)
- (a) Over-limit: deposit max_result set to 0 in both engines (probes/result_limit_mutant_784.diff), probes/result_limit.py, log probes/result_limit_784.log:
  - C++: no answer, exit -6 (SIGABRT), stderr "snc: handler contract violated: result larger than max_result (op Account.deposit)", balance after restart 1000000 (deposit not kept).
  - Rust: same: no answer, -6, the same line exactly, no panic text, balance 1000000.
  - Op names in Rust match C++'s register names for all 7 account ops.
  - Mutant: put back the old assert!: faults test a_broken_operation_ends_the_server fails (caught).
- (b) Lease block mutants (rust/src/lease.rs), each run on cargo test, faults server tests and test_server_cli on Rust (probes/mut784_*.log):
  - insist on a full 65,536-ID block in the retry filter: test_server_cli fails (c10's 8-ID block): caught.
  - full block in filter and in take(): caught by 3 unit tests and test_server_cli.
  - retry filter removed (takes a zero-ID block): test_server_cli fails: caught.
  - filter and take() length check both removed (accepts shorter than asked): unit test lease.rs a_block_is_taken_only... fails: caught.
  - one ID enough in both places: unit test fails: caught.
  - only the retry filter set to ">= 1": NOT caught (N1).
- C++ take_leases (tools/control.h) asks again while hi < lo + n shards; Rust's filter matches.
- test_server_cli: C++ pass, Rust pass.
- Rust suite per rust.yml (including the new faults --test server step): 196 passed, 0 failed; run_on_engine 8 pass / 47 not yet / 7 no server; cross_engine 6/6, ring 1/1, differential 3 seeds 8/8 (probes/suite_784.log).
- The #775 probe at this head: in every case the two engines behaved the same as at 775 (probes/p775_rs784.log).

## Note
- N1: no test starts with more than one shard and gets a block shorter than the shard count but not empty. A Rust that refuses there instead of asking again (as C++ does) passes every test. The failure is safe (it refuses; it does not mint more than it has).

## Not run
XFS/btrfs placement, durability job, loom.
