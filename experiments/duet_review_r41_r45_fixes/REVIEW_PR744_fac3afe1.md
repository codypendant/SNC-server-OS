# Duet review: PR #744 "Rust Stage 1: every ObjectID comes from a lease block of the C++ witness"

- **Head reviewed:** `fac3afe16b11e4e1a78a587832d372adec8f0cd0` (rechecked with `gh api` just before finishing).
  The head moved twice during the review (2399c311 -> e5967a2d -> fac3afe1); everything below was rerun at fac3afe1
  unless marked. PR-specific changes since 2399c311: 743's `a5fda400` (spare.tmp with only a header block accepted),
  743's `1d613fc2` (a C++ atomic group cut off before its last record ends the log), `fac3afe1` (main's new
  format_vectors test given a lease authority). The rest is main (#722, #734, #739, #740, #741, #751, #753, #754),
  not reviewed here.
- **Codex:** APPROVE at `e5967a2d` (static, "No local rerun"). **No Codex verdict at `fac3afe1`.**
- **Verdict: APPROVE at `fac3afe1`**, non-blocking notes N1 to N5. Codex still needs to see `fac3afe1` (1d613fc2 is
  engine code it has not reviewed).

## Ran (at fac3afe1)
- C++ Release build (snc_server, snc_witness, snc_ctl, xengine, snc_bench), -j2.
- `SNC_REQUIRE_DIRECT=1 cargo test --release`: all ok, 0 failed (cli 4, crash 2, format_vectors 6, lease_blocks 11,
  lease_reuse 3, recovery 13, server 2, shard 18, u7 6, lib unit tests).
- `--features faults --test placement --test init_crash`: 1 + 1 passed.
- cross_engine `--ignored` (SNC_CXX_XENGINE): 5/5. differential `--ignored` (SNC_CXX_SERVER) seeds 1, 2, 3: 3/3 each
  (incl. cxx_serves_a_rust_directory_and_repeats_no_id, a_rust_and_a_cxx_server_never_share_a_directory).
- `tests/run_on_engine.py` (CI mode): 3 pass, 50 not yet, 7 starts no server, exit 0.
- Codex's two negative cases myself, recursive snapshots incl. empty dirs, at the library `Shard::start` entry and with
  the **real snc_rs_server + real snc_witness** (authority port closed; a second witness = other authority): every
  case refused, directory byte-for-byte and dir-for-dir unchanged. Also: block below the recorded one, block of
  authority 0, out-of-range block: refused, unchanged.
- strace of a new nested `--data-dir X/b/c`, both servers: mkdir then parent fsync per level on both (claim holds; at 2399c311).
- SIGKILL 0-40 ms into three successive starts of a new dir, 25 dirs: all start cleanly afterwards.
- C++ dir (40 creates, SIGTERM) under Rust: refused "ckpt written by another engine", unchanged.
- Mutants, each caught and restored: late write_fence removed; fence written before admission (2 tests fail);
  interrupted-init files removed before leases.take; "ID already in the log" check dropped; recorded-authority check
  dropped (unit test); spare check from byte 0 / from 2 blocks (at e5967a2d); group walk disabled
  (`torn_group_ends_the_log` fails); a whole group silently treated as torn (`a_whole_record_..._refused_not_dropped`
  fails). 9 of 9 caught.

## Read
lease.rs, node.rs, shard.rs create/start/recovered, space.rs hold/encode/foreign_state, wal.rs segments/scan and the
group walk, tests/lease_blocks.rs, testdir.rs, differential harness, C++ storage.cpp spare take/recovery.
One lease per start (Minter::new(block.lo), 64-bit seq); `hold` sets next_lease = lo+1, so C++ continuing in the block
cannot reuse lease lo.

## Notes (non-blocking)
- **N1 (run): symlinked superblock files are followed by both engines.** Dir B with superblock.a/.b -> live space A's
  files: Rust and C++ both start and rewrite A's superblock files. The PR's link refusal covers WAL files, io_fence,
  role only. Parity with C++, not a regression; suggest a ledger row. Also (run): interrupted-init leftovers with
  superblock.a as a link: Rust deletes the link (target untouched) and initializes (unfinished_init checks names only).
- **N2 (run): 743 items.** Newest of 10 segments deleted: starts with 57,600 of 60,001 objects. Only segment truncated
  to 0 / 4096 bytes: starts with 0 objects. Now stated as limit U-1 (Fable reports C++ does the same; I did not run C++
  on the truncation cases). spare.tmp = valid header + zeros: now accepted (refused at 2399c311).
- **N3 (read, not run): Rust ignores spare.tmp's first block entirely.** C++ adopts a header-only spare of this stream
  as the next segment and stops on one naming another stream/space or an existing segment. No records lost either way.
- **N4 (read): atomic groups.** A group whose records continue into a following segment would make Rust refuse (gap),
  fail-closed; inferred, not run. Rust never writes groups.
- **N5 (process):** this head carries PR 742 at `b746a151`; 742 is now at `90d7153e` (runner, rust_tests.txt `; seen`
  texts incl. the t2b_dir row this PR turns to pass). The next merge will conflict there and is a new head to review.
- Minor: `testdir::leases()` (stand-in authority) ships in the library, not cfg(test); unreachable from the binary.

## Not run
dm-log-writes / storage-fault CI jobs; XFS/btrfs placement; power loss; `--all` at this head; Rust witness tests from
main; clippy/fmt; multi-member `--leases` with a foreign first member; restored witness state (AFR-R-19, stated limit).
Probes: /tmp/duet744/out/probes/duet_probe.rs, duet_xprobe.rs, nest.sh.
