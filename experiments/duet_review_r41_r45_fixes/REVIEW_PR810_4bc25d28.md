# Duet review: PR #810 at `4bc25d28`

- **Head:** the review started at `e027a936`. The head moved twice while I worked: to `4b43e0c3` (merged main, took in PR #808, which is now closed and not merged, renamed failed calls, tightened c5) and then to `4bc25d28` (admin kept-connection order, stricter c5). Checked with gh api at the end: `4bc25d28`, open. Results below say which head they ran on.
- **Codex:** no "Codex independent review" comment on #810 or #808 at the end.
- **Verdict: HOLD at `4bc25d28`.** The TCP_NODELAY and wal-as-file tests are real on both engines. But (1) #808's half-read off-by-one mutant (A1) and heavy-queue mutant (A3) still pass every test. (2) The ring, overflow and idle-spin rows are pinned only by matching source text. Mutants that keep the text and change the value pass on both engines.
- **Does #810 close #808's three survivors?** Only A2 (evict the newest). A1 (257 held) and A3 (queue 16 vs 17) still survive at `4bc25d28`.

## Ran (C++ Release, Rust release, -j2, OpenSSL 3.5.10)
| What | e027a936 | 4b43e0c3 | 4bc25d28 |
|---|---|---|---|
| test_server_cli.py, C++ | pass | pass | pass |
| test_server_cli.py, Rust (run_on_engine) | pass | pass | pass |
| numbers.rs | 1/1 | 1/1 | 1/1 |
| `SNC_REQUIRE_DIRECT=1 cargo test --release` | 151 pass, 26 ignored | 151 / 26 | 151 / 26 |
| `--features faults` placement/init_crash/server | 17 pass | 17 pass | not run |
| cross_engine --ignored | 6 pass | 6 pass | not run |
| ring --ignored | 1 pass | 1 pass | not run |
| differential, seeds 1-3 | 10 pass each | 10 pass each | not run |
| c11 alone, 5 runs per engine (p810_c11.py) | 5/5, 5/5 | – | – |

I didn't run the superblock-placement step on ext4, XFS or btrfs (it needs a loop mount and sudo), or C++ ctest against the C++ mutants.

## Mutants (probes/mut810*.sh, run810_*.sh; logs in probes/)
| Mutant | numbers.rs | cli (engine) | Rust suite | Result |
|---|---|---|---|---|
| R1 Rust drop `set_nodelay` | pass | **fail** (all 3 heads) | – | caught |
| C1 C++ drop setsockopt in accept_all | pass | **fail** (both heads run) | – | caught |
| R8 Rust nodelay true then false | pass | pass | – | survives |
| R2 Rust `RING = 512` (text changed) | **fail** | pass | – | caught by text only |
| R3 Rust `mesh(n, RING/2, RING)` | pass | pass* | **fail** (worker unit test, existed before #810) | caught by an older test |
| R4 Rust `mesh(n, RING, 4*RING)` | pass | pass | **hang**: worker unit test ran 19+ min | caught by an older test, as a hang |
| R5 Rust idle spin x100 | pass | pass | 151 pass; differential seed 1 passes | **survives** |
| C2 C++ ring slots /2 at use | pass | pass | – | **survives** |
| C3 C++ overflow x4 at use | pass | pass | – | **survives** |
| C4 C++ idle spin x100 | pass | pass (2 heads) | – | **survives** |
| C6 C++ `ring_slots = 512` added after the 1024 line | pass | pass | – | **survives** |
| R6 / R6b Rust one wal-dir check made lenient | pass | pass | – | survives (redundant check) |
| R6c Rust both wal-dir checks lenient | pass | **fail** | – | caught |
| C5 C++ wal-not-dir returns | pass | **fail** | – | caught |
| R7 Rust TYPE_ID+1 at use | pass | **fail** | – | caught |
| A1 half-read `>=`→`>` | pass | pass (all 3 heads) | – | **survives** |
| A2 pop_back | pass | pass at e027; **fail** at 4b43 and 4bc2 | – | caught |
| A3 queue `>`→`>=` | pass | pass (all 3 heads) | – | **survives** |

\*R3 failed its first cli run on c5's HEALTH `< 1 s` timing check (a flake). A rerun passed. That timing check was dropped at 4bc25d28.

## Findings
- **F1 (HOLD): c5's threshold is off by one, so A1 survives.** My probe (p810_evict.py) gives exactly **45** evictions on both engines, every burst: 300 connections plus the HEALTH connection, minus 256. The test asks for `>= 300 - 256` (44), and A1 makes exactly 44. Fix: assert that exactly 45 are evicted, that `len(gone) == 45` with `gone == idle[:45]`, and that `adm_half_hw == 256`.
- **F2 (HOLD): no test covers the 16+1 heavy queue or `NO busy` on either engine** (A3). This is unchanged from #808.
- **F3: ring_slots, overflow_limit and idle_spin_us are checked by matching source text.** The PR body says so. C2, C3, C4, C6 and R5 change the value and pass everything I ran. Rust's ring and overflow sizes are held only by older worker unit tests, and R4 makes one of those hang instead of fail. Both rows' Rust text is the same `RING: usize = 1024;` line, so nothing ties overflow to `mesh()`'s third argument. Before these rows are marked complete, they need a behaviour test (for example, the number of requests before `Overloaded` across shards, and the time before the shard sleeps).
- **F4: the TCP_NODELAY hook checks the call, not the socket.** It counts any `setsockopt(TCP_NODELAY, nonzero)`, on any fd, and ignores whether the call succeeded and any later `0`. R8 survives. It can't pass when the call isn't made: R1 and C1 are caught. To check the accepted socket itself, the hook could match the fd that accept/accept4 returned, or call getsockopt afterwards.
- **F5 (hygiene):** when the c11 nodelay assert fails, `Node` isn't stopped. After C1 I found a leaked `snc_server` still running about 25 minutes later. Use try/finally.
- fail_calls.cpp works by LD_PRELOAD and dlsym(RTLD_NEXT). Rust's std calls go through libc, so they are interposed too (R1 shows that). Each `ended()` case needs the server to exit within 30 s with the expected words, so a call that is never made fails the test instead of passing silently.

## Read
- `git diff origin/pr808 origin/pr810` at e027a936, then e027a936..4b43e0c3 and 4b43e0c3..4bc25d28 (conn.rs `Failed`, the bind/socket naming, c5/c9/c10/c11, gauges, admin kept-connection order). I didn't review the C++ and docs parts of the main merge.

## Run vs inferred
- Everything in the tables was run. Inferred: why R6 and R6b each survive alone (two independent checks). I didn't investigate C++ `adm_half_hw=53` after the first burst.
