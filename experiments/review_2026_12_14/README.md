# Third-reviewer findings, 2026-12-14 (Claude, investigation branch)

Engine under test: main at `fc2a6f42` (#283), Release build, one Linux cloud container. Nothing here changes the
engine; this directory only drives it. Not part of the build or of ctest.

Run everything: `sh experiments/review_2026_12_14/run.sh SRC BUILD` (SRC = the checkout, BUILD = its cmake build dir).
Output of one full run on `fc2a6f42`: [output_fc2a6f4.txt](output_fc2a6f4.txt). Python helpers are in `snclib.py`
(`SNC_BUILD` names the build dir); `p_slotstate_delete.py` and `p_repl_steal.py` also import helpers from `tests/`.

Labels: RUN = reproduced by running (counts given); INF = inferred from reading only.

## Findings, worst first

| # | Severity | Finding | Evidence | Cause (file:line at fc2a6f42) |
|---|---|---|---|---|
| F1 | high | A client can delete its own System.Session object, after which an already-applied sequenced request runs again. INDEX on the session index (`0x80000001`, key = client_id) returns the session ID; a plain DELETE of it answers OK; resending the applied deposit (same client_id, seq) moves the balance 1100 -> 1200, op_count 1 -> 2, and it survives a restart | RUN, `p_session_delete.py`, same result on every run (4 by the fuzzing helper, 3 by me) | `Shard::run_delete` (`src/core/shard.cpp:806`) and `run_create` (`:733`) never refuse system type ids 1 and 2; the INDEX branch of `src/net/server.cpp` serves the reserved indexes `0x8000000x` |
| F2 | high | The same DELETE on a SlotState object (INDEX `0x80000002`, key = slot) after a completed move answers OK on both groups. Before a restart the destination still reports serving=1 with proof=missing and STATUS unproven=0. After restarting the destination every object in the slot answers E_MIGRATING there and E_MOVED at the source: the slot is served by nobody | RUN, `p_slotstate_delete.py`, 4 of 4 | as F1; the in-memory serving state is not recomputed when the object is deleted |
| F3 | medium | Clients that send but never read grow server memory without bound: about 27.7 MB per connection pipelining TOPOLOGY (10 connections: 5 MB -> 282 MB RSS). No cap on client connections | RUN, `p_noread_mem.py N` | `kMaxQueuedOut` (8 MiB, `src/net/conn_set.cpp:21`) is checked only before a read; one 64 KiB read dispatches about 1365 frames whose answers are all appended to `out` |
| F4 | medium | Any TCP connect to a standby's replication port replaces the primary's link, before any Hello. About 20 stray connects/s raised sync create latency from about 1 ms to 40-160 ms; a connect every 2 ms timed out creates (5 s) in some runs. Not the documented "no authentication" gap: a port scan or health check does it | RUN, `p_repl_steal.py`, 4 runs (2 with 5 s timeouts) | `Receiver::poll` (`src/core/replication.cpp`, accept path near `:750`) drops the current connection on every accept |
| F5a | low | A client that sends a request and then half-closes (`shutdown(SHUT_WR)`) loses every durable-write answer, though the write is applied: 20 of 20 CREATE answers lost, the accounts exist | RUN, `p_halfclose.py` | `read_conn` in `src/net/conn_set.cpp`: recv()==0 closes the connection before the async answer arrives |
| F5b | low | The sequenced flag with an args body shorter than 16 bytes is silently treated as unsequenced and the bytes dropped: GET_BALANCE with 8 garbage bytes answers OK instead of E_BAD_ARGS | RUN, `p_seq_short.py` | SeqPrefix handling in `src/net/server.cpp` |
| F6 | low-medium | One mistyped `--standby` start permanently demotes a primary. `recover()` removes `DIR/lease_authority` and writes role `standby` before the configuration checks that then throw (here: authority mismatch); every later start as primary is refused ("never verified"). The role write already had this exposure before #279; #279 adds the deletion | RUN, `misdirected.cpp`; the authority file is written by hand in place of one a HelloAck would write | `src/core/engine.cpp:1006-1013` run before the checks at `:1059` and later. Suggested: read the superblock and run the checks before step 0 |
| F7 | medium | An index lookup answers at once from an undurable delete or key change; a crash then brings the object back under its old key. Same class as U-7 | RUN, `idx_repro.cpp` (delete and `key` variants), first found 2026-12-13 at `cb6d4967`, still present at `fc2a6f42` | delete removes the index entry when applied (`shard.cpp:856`); `index_find` (`:1308-1321`) filters only additions by `durable()`. Already written up as AFR-R-36 on the unmerged branch `claude/afr-r36-index-durability` (`2741d3f`) |
| F8 | low | A `DIR/history` file with a valid CRC and a stream count of 65536 makes recovery loop forever instead of failing closed | RUN, `u16loop.cpp`: n=65535 starts, n=65536 is killed by `timeout` (exit 124) | `read_history` accepts `n <= 65536` (`src/core/storage.cpp:201`); `open_history` loops with a `u16` index (`engine.cpp:221`, `:229`, `:241`). Fix: `std::size_t` index, or reject `n` above the stream count |

## Read only (INF, not run)

- With `--control`, each admin `MOVE` connection gets its own detached thread, unbounded in number (`tools/snc_server.cpp:1623`).
- `fill_resp`'s E_NO_MEMORY on a forwarded reply (`shard.cpp:1729`) comes after the op ran, so a resend
  applies it twice; no shipped type has a result large enough to reach it.
- A pre-#279 binary started with `--standby` on a directory written by a #279 primary keeps the primary-written
  authority record (no marker, no version gate); matters only with RL-B-style overlapping authorities.

## Checked and holding at fc2a6f42

- Rust: `cargo test --release` all pass; C++ ctest 71 of 71 (`test_pilot` fails only in a shallow clone, which hides
  the ancestry it checks; it passes with full history).
- AFR-R-33 storage repro (`experiments/afr_r33_torn_group/repro.cpp`): the dropped LSN is no longer delivered.
- `experiments/afr_role_loss/run.sh SRC BUILD impl`: all expected outcomes hold; RL-B still 8 of 8 (recorded, UNRESOLVED).
- U-7 crash repro (`experiments/u7_refusal_durability/repro.py`), run at `cb6d4967` on 2026-12-13: refusal, existence
  and overload all "no probe answered from state the crash lost". No U-7 code changed since.
- No sequence found in #279 that lets a directory start as a primary when it should not, within one authority.

## Not checked

- Power-loss tests (`dlw.py`): no dm-log-writes in this container.
- The seed port was not fuzzed.

## Third-reviewer read of PR #284 (space lineage, docs) — INF, nothing run

- Agree with Codex that N4b closes SL-5 for objects that move: block-minted IDs come from disjoint blocks of one
  lineage, and counter IDs never move.
- N4 says each side checks the peer's authority itself; in fact each side compares its record with a value the move
  driver relays over the unauthenticated admin port. That guards against misconfiguration, not against a driver bug
  that relays the wrong field. The implementation tests should include a driver that forwards a wrong value.
- D7's cost is larger than stated: F6 and the client-deletable system objects (F1, F2) add more ways for intact data to
  become unservable with no repair path. An audited offline recovery path should be decided with D7, not after.
- Cluster admission: agree it must fail closed. Since deleted and checkpoint-reclaimed IDs cannot be rebuilt from disk,
  the only rule shown safe so far is to refuse any directory not created under the authority from the start.
