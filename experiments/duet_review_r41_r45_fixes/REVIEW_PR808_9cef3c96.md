# Duet review: PR 808 at `9cef3c96`

"Rust: the admin queue of C++, and tests for limits and failed system calls on both servers"

- **Head:** `9cef3c96b7aa8632d91782730e4043ca5d2a9d2c`, checked at start and at end of this review (unchanged). Base: merge-base `4e17e477`; main at end `6fc215fe` (GitHub: mergeable).
- **Codex:** no "Codex independent review at `<sha>`" comment on PR 808 at start or at end.
- **Verdict: HOLD at `9cef3c96`.** The one code change (admin backlog 256) is right and its test catches a mutant. But the PR says its tests cover the admin limits ("over 256 silent admin connections, the oldest are closed"), and three of my mutants of those limits pass every test. The PR also says "same admin queue as C++"; run side by side, the two queues still differ in two ways (F2, F3).

## Ran (all at 9cef3c96; C++ = Release build of main, whose C++ is identical to the PR's)
- fmt, clippy `-D warnings` (with and without `faults`): clean.
- `SNC_REQUIRE_DIRECT=1 cargo test --release`: 151 passed, 0 failed (26 ignored, run below). `--features faults` placement/init_crash/server: 17 passed.
- cross_engine `--ignored`: 6/6. ring `--ignored`: 1/1. differential seeds 1, 2, 3: 10/10 each.
- `tests/test_server_cli.py` on C++ (c1–c11): ok. On `snc_rs_server` through `run_on_engine.py`: pass.
- Probes (`probes/p808_admin.py`, `p808_admin2.py`, `p808_port.py`), each on C++, on Rust at this head and on Rust at main.
- 6 Rust mutants (`probes/mut808.sh`, output in `probes/mut808.out`). None of them changes the text that `numbers.rs` looks for.

## Results, run (not inferred)
| Probe | C++ | Rust 808 | Rust main |
|---|---|---|---|
| 300 silent connections in a burst: connects over 0.9 s | 0 | 0 | 8 |
| 1200 in a burst (4 runs): connects over 0.9 s | 0,0,0,0 | 15,32,13,13 | 27 |
| 1200 in a burst: evicted | 945 | 689 | 433 |
| Both shards stalled, 30 STATUS: answered / `NO busy` | 17 / 13 | 17 / 13 | 17 / 13 |
| Same, answers in the order they were sent (20 ms apart; 1 ms apart, 3 runs) | yes; 3/3 | yes; 2/3 (10 answered after 13) | yes |
| HEALTH while shards are stalled | ≤1 ms | ≤1 ms | ≤1 ms |
| 300 half lines, then HEALTH: answered, adm_half_hw | yes, 256 | yes, 256 | yes, 256 |
| `--port 65535 --shards 2` | says `ports 65535-65536`, listens on 65535 and a random port | the same | – |

Mutants, each checked with numbers.rs, then test_server_cli.py on Rust, then my probe:
| Mutant | numbers.rs | test_server_cli | my probe |
|---|---|---|---|
| A1 half-read bound off by one (`>=`→`>`, 257 held) | pass | **pass (survives)** | adm_half_hw 257 vs 256 |
| A2 evicts the newest, not the oldest (`pop_front`→`pop_back`) | pass | **pass (survives)** | – |
| A3 heavy queue off by one (`before > 16`→`>=`) | pass | **pass (survives)** | 16 answered vs 17 |
| A4 a failed epoll MOD ignored | pass | fail (caught) | – |
| A5 a failed epoll ADD of a client ignored | pass | fail (caught) | – |
| A6 backlog put back to 128 after 256 (text kept) | pass | fail (caught, c5) | – |

## Findings
- **F1 (HOLD): the limit tests don't pin the limits.** c5 only asks that, in one of 5 tries, at least 44 of 300 connections are evicted. That passes with a bound of 257 (A1), with the newest evicted instead of the oldest (A2), and with no check on HEALTH's `adm_half_hw`. The PR's claim "the oldest are closed" is not tested. No test on either server covers the 16+1 heavy queue or `NO busy` (A3 survives). What would fix it: on both engines, assert `adm_half_hw == 256` and exactly `300 - 256` evictions; check that the first connection gets EOF and the last one doesn't; and send 30 STATUS with both shards stalled (`DEBUG STALL`) and assert exactly 17 answers and 13 `NO busy` (my p808_admin.py does this).
- **F2: Rust still loses SYNs on bigger bursts.** The 256 backlog fixes 300 connections (run: 8 slow clients → 0). At 1200, Rust still makes 13–32 clients wait about 1 s, in 4 of 4 runs; C++ makes none wait. My inference about the cause: Rust starts a thread for each accepted connection, so it accepts more slowly than C++'s poll loop. If so, it isn't new in this PR. But the title says "same admin queue", and a witness's admin probe that waits 1 s during a flood is the original complaint. Either fix it or name the limit in the README and the PR.
- **F3: Rust doesn't answer heavy requests in the order they were sent.** C++ uses a FIFO deque, and its loop comment says "answered in order". Rust's `turn` is a `std::sync::Mutex`, which isn't FIFO. I saw requests out of order in 1 of 3 runs with STATUS sent 1 ms apart, and in 3 mutant runs that don't touch ordering. This isn't new in this PR. It isn't listed among the differences.
- **N1: the new c7 line freezes a bug that both engines have.** With `--port 65535 --shards 2`, both print `ports 65535-65536` and put shard 1 on a random ephemeral port (run). The test calls this expected. It should be a refused start, on both, in its own PR. Until then, the test shouldn't make it a contract.
- **N2:** the 808 content is now also inside PR 807's head `a9641c74`, together with PR 810 (see REVIEW_PR807). Merging 807 would merge this PR too.

## Read
- The whole diff against main, the PR body, `tools/admin_loop.h` (the queue, half-read, out and kept sets), `rust/src/bin/snc_rs_server/admin.rs`, `sys.rs::set_backlog`, and the epoll ADD/MOD sites in `conn.rs`.
- `tests/fail_calls.cpp`. It counts IPv4 stream sockets and ADD/MOD apart. The `add:{2+rust}` index depends on how many internal fds each engine registers, which makes it brittle, though correct now.

## Not run
- The `rust.yml` durability job (dm-log-writes, c7.py): it needs device-mapper modules that this host doesn't have. c7.py's only change is a 40 s deadline in place of 800 tries.
- The btrfs/XFS placement CI step. Clients that never read a reply big enough to block: GAUGES (9 KB) fits in the socket buffers, so the 64-reply out bound and the write deadline weren't exercised. TLS mode. `ip`/`unshare` network namespaces (no `ip` here; tests ran in the host namespace).
