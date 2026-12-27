# Duet review: PR 747 "Rust Stage 1: one pinned server thread that no client can block"

- Head reviewed: `ed7089b84d039be49e531c84a25b78dd01de2a59` (moved from 4f91fe40 during the review at 17:49 UTC; the move
  merges PR 743 at bb4a8b5e, PR 744 and main; this PR's own diff in rust/src is unchanged apart from merge context in
  sys.rs/lib.rs, checked by diffing pr744..pr747 at both heads).
- Scope: own commits 1502dae0 (server loop) and 1947cc3f (tests only), i.e. `git diff origin/pr744 origin/pr747`.
- Codex status: no "Codex independent review" comment and no GitHub review on either head (checked 18:03 UTC).
- **Verdict: APPROVE at ed7089b8** (own code: 1502dae0 + 1947cc3f). Notes below, no blocker.

## Ran (all at ed7089b8 unless stated; RUN)
- `cargo build --release --all-targets`, `cargo fmt --check` (PR files clean), `cargo clippy --all-targets --release
  -D warnings` with and without `--features faults`: clean.
- `SNC_REQUIRE_DIRECT=1 cargo test --release`: 92 passed, 0 failed (lib 22, cli 4, conn 7, crash 2, lease_blocks 11,
  lease_reuse 3, recovery 13, server 6, shard 18, u7 6); ignored cross_engine/differential/witness run separately.
- `--features faults --test placement --test init_crash`: 2 passed.
- CI cross-engine steps against my own C++ Release build (cbuild, same C++ source): run_on_engine.py "50 not yet,
  3 pass, 7 starts no server", no fail; cross_engine 5/5; differential seeds 1,2,3: 3/3 each.
  test_server_cli.py (incl. new c6) passes on C++ and on Rust (run at old head 70cbf1bb build; C++ unchanged).
- Duet probes (probes/duet_probe.rs):
  - p1 staller pipelining map requests + durable deposits, never reading: other client's 200 durable deposits, worst
    3.6 ms. PASS.
  - p2 1000 idle conns, 50 half-frames never finished, 20 clients that shut both sides with 2000 deposits owed:
    other client worst 22 ms over 100 deposits. PASS.
  - p3 slow fdatasync (LD_PRELOAD shim, 300 ms): another client's reads waited 280 ms. Expected for this slice (the
    PR says nothing is read while the sync runs); PR 749 addresses it. Not a finding.
  - p4 one reading client, deposit + 19,999 durable reads per write, 300 ms sync, 3 s: 280,000 sent, all answered,
    no close, peak RSS 3.2 MB.
  - p5 kill -9 while a WAL pwrite is held (150 ms), 5 rounds: recovered version >= max acknowledged every round.
- Mutants (each applied, suite run, restored; same results at 4f91fe40 and ed7089b8):
  - M747a settle closes an eof client with answers still owed: CAUGHT (conn.rs answers_after_the_client_shut_its_side_reach_it).
  - M747b no OUT_SOFT check in run_frames: CAUGHT (conn.rs a_client_that_does_not_read_is_held_back and one other).
  - M747c drop `pending.is_empty()` from the sleep condition: SURVIVED. INFERRED harmless: held-back frames run only
    in a flush that follows an event of the same turn, which resets `idle`, so the next turn never sleeps first. This
    matches the PR body's own surviving mutant; the guard is redundant, not wrong.

## Read
conn.rs (all), snc_rs_server.rs loop, flags.rs (--cpus, --spin, default shards), sys.rs (epoll, affinity),
tests conn.rs/server.rs; compared with src/net/conn_set.cpp, src/native/runtime.cpp pinning, tools/snc_server.cpp
parse_cpus and shard count.

## Attack results
- Stalled client (D-8): fixed. RUN p1, p2 and the PR's own test.
- Limits: OUT_SOFT 1 MiB / OUT_HARD 8 MiB, accept 16 per poll, EPOLLERR/HUP close, settle drops EPOLLIN past soft:
  same rules as conn_set.cpp (READ). --cpus parsing ("1,,2", "1,", ",") matches C++ parse_cpus (READ, not run).
- Answer order: a Now answer (TOPOLOGY, CLUSTER, BadArgs) now overtakes an earlier write's answer in the same turn,
  where the old loop answered in order. Execution order per connection is unchanged (one thread, frames in order).
  RO-1/AFR-G-19 allow answers out of order (READ docs/AFR_REQUEST_ORDER_DESIGN.md), so not a finding; noted because the
  old Rust loop did keep answer order.
- Accept out of descriptors: Rust rests 100 ms, C++ spins; recorded as a divergence in the plan ledger by the PR.

## Notes (non-blocking)
1. M747c survivor: the explicit guard is dead code under the current loop (INFERRED); fine to keep.
2. If the sync thread or epoll fails, `run` returns an error and the process exits 1 ("epoll"), fine.

## Not run
dm-log-writes and c7.py durability jobs (no device-mapper in this VM); bench numbers; multi-NUMA claim; RO order test
(needs several shards, not in this slice).
