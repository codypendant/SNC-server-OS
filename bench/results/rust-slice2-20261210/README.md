# Rust shard vs C++ engine, slice 2 (2026-12-10): EXPLORATORY

**Exploratory, not counted results.** Nothing here was preregistered. None of these differences is a property of
Rust or of C++: the two implementations differ in architecture (below), and the machines are shared VMs. Counted
Rust/C++ comparisons wait for the comparison plan cody asked for (2026-12-10 05:22 UTC).

Harness: `rust/bench.py`, `rust/examples/shard_bench.rs`, `rust/examples/segment_bench.rs`; `summarize.py` makes the
tables from the CSVs. Run 2 (`run2-*.csv`, tables below) adds the deep-batch and tmpfs cells and records replayed;
run 1 (`run1-*.csv`) is the first pass. 3 reps per cell, engines alternating first/second, fresh data directory per
run, medians with (min-max). One shard, no checkpoints, 100,000 accounts, deposits of 1 (20% GET_BALANCE where
marked).

Environments: (B) GitHub-hosted ubuntu-24.04, 4 vCPU AMD EPYC 7763, rustc 1.100.1, C++ RelWithDebInfo, run
48478706015 at d8ff05c. (A) the cloud dev container, 4 vCPU, ext4 on virtio, same commit.

## What the harnesses really do (verified in source)

- Rust `shard_bench`: one thread, lock step. Issue `depth` ops, `commit()` (one `pwrite` + `fdatasync` on an
  O_DIRECT segment, synchronous), release every reply, repeat. Nothing executes while the sync runs. Latency is per
  batch, which in lock step is each op's latency.
- C++ `snc_bench` (`bench/snc_bench.cpp`, `src/core/storage.cpp`): the client is a driver on the shard's own thread,
  refilled from the shard's poll hook, so `depth` ops stay outstanding continuously. The WAL is double-buffered:
  `start_flush` swaps buffers and submits one `RWF_DSYNC` write through io_uring, and the shard keeps executing into
  the other buffer while it is in flight. A flush starts when the 50 us group-commit timer expires (or a size
  threshold), and spare segments are prepared in the background (`take_spare`). C++ segments are `fallocate`d,
  Rust's are sparse.
- So the depth-32 disk rows measure the disk's sync, not the engines; the depth-1 rows mostly measure the C++
  50 us timer (with `--group-commit-us 0` the C++ engine did 10,721 and 9,966 ops/s in A, the same as Rust).
- `deep` raises depth to 1,024 and 4,096 so one sync covers far more ops. `tmpfs` puts the data directory on
  /dev/shm (Rust falls back to buffered writes, C++ runs with `--no-direct`; syncs are no-ops): outside the
  durability contract, only to expose execution cost. cpu us/op = the process's user + system time (incl. the
  100,000-account load and, for C++, any other threads) divided by ops; no reopen in these cells.
- Recovery: Rust `Shard::open` (scan every segment, replay, fsync recovered segments, new segment) vs `snc_bench`'s
  restart (WAL replay, no checkpoint image). Normalised per million records replayed, since the engines wrote
  different amounts in the same seconds.
- Server rows: `net_bench` closed loop against `snc_rs_server` / `snc_server --shards 1`; they measure the Rust test
  binary (thread per connection, one channel, blocking reply writes D-8, APPLIED replies wait D-7).

## (B) GitHub-hosted VM, run 2

```
section  secs depth reads | rust ops/s               | cxx ops/s                | ratio | extra
engine     10     1     0 | 4805 (3320-5315)         | 3859 (3012-4189)         |  1.25 | p50/p99 us rust 168/471 cxx 209/451; recovery rust 0.65s/0.15M rec (4.37 s/M) cxx 0.87s/0.14M rec (6.13 s/M)
engine     10    32     0 | 127537 (60069-137081)    | 125927 (113490-133246)   |  1.01 | p50/p99 us rust 213/462 cxx 209/590; recovery rust 1.90s/1.38M rec (1.37 s/M) cxx 1.69s/1.36M rec (1.28 s/M)
engine     10    32    20 | 131329 (128377-142005)   | 117744 (90294-122193)    |  1.12 | p50/p99 us rust 201/511 cxx 270/655; recovery rust 1.80s/1.15M rec (1.53 s/M) cxx 1.60s/1.04M rec (1.48 s/M)
deep       10  1024     0 | 654163 (479866-656128)   | 739172 (471056-743435)   |  0.88 | p50/p99 us rust 1456/3093 cxx 803/1835; cpu us/op rust 1.16 cxx 1.06
deep       10  4096     0 | 527455 (332136-582844)   | 542511 (372903-556097)   |  0.97 | p50/p99 us rust 6288/14409 cxx 4850/21496; cpu us/op rust 1.14 cxx 1.06
tmpfs       3    32     0 | 862918 (852978-882216)   | 503530 (497566-505006)   |  1.71 | p50/p99 us rust 37/47 cxx 48/60; cpu us/op rust 1.21 cxx 2.22
tmpfs       3  1024     0 | 895530 (855958-928757)   | 1072196 (998008-1072247) |  0.84 | p50/p99 us rust 1138/1257 cxx 475/885; cpu us/op rust 1.17 cxx 1.08
recovery    3    32     0 | 128531 (43631-139265)    | 132758 (128355-137658)   |  0.97 | p50/p99 us rust 226/601 cxx 197/418; recovery rust 0.65s/0.49M rec (1.41 s/M) cxx 0.67s/0.50M rec (1.34 s/M)
recovery   30    32     0 | 120732 (112738-128827)   | 123807 (82696-124311)    |  0.98 | p50/p99 us rust 221/567 cxx 213/557; recovery rust 5.31s/3.72M rec (1.34 s/M) cxx 4.78s/3.81M rec (1.25 s/M)
server     10     1     0 | 3656 (2813-5106)         | 4956 (4802-6322)         |  0.74 | p50/p99 us rust 360/1049 cxx 303/721
server     10    32     0 | 176760 (155688-187345)   | 160434 (153258-176619)   |  1.10 | p50/p99 us rust 303/639 cxx 328/721
server     10    32    20 | 179294 (159807-181687)   | 180262 (164289-193892)   |  0.99 | p50/p99 us rust 303/836 cxx 336/852
commit mode | create ms | commits/s (min-max) | p50 us | p99 us | max us
4096 fallocate | 1.3 | 5463 (3500-5597) | 156 | 546 | 142909
4096 sparse | 0.4 | 4569 (4174-5045) | 162 | 462 | 114407
4096 zeroed | 239.4 | 14441 (6687-15924) | 58 | 129 | 38383
65536 fallocate | 1.3 | 3499 (3468-3615) | 173 | 996 | 7776
65536 sparse | 0.2 | 3099 (3004-3259) | 184 | 1119 | 15194
65536 zeroed | 250.2 | 4233 (4065-4264) | 88 | 1408 | 3327
```

## (A) Cloud container, run 2

```
section  secs depth reads | rust ops/s               | cxx ops/s                | ratio | extra
engine     10     1     0 | 10599 (10539-11002)      | 6343 (6235-6424)         |  1.67 | p50/p99 us rust 88/208 cxx 139/303; recovery rust 1.08s/0.21M rec (5.24 s/M) cxx 0.99s/0.16M rec (6.03 s/M)
engine     10    32     0 | 219649 (208412-227536)   | 190636 (182586-194986)   |  1.15 | p50/p99 us rust 136/291 cxx 131/328; recovery rust 3.48s/2.30M rec (1.58 s/M) cxx 2.37s/2.01M rec (1.18 s/M)
engine     10    32    20 | 213366 (204751-213740)   | 215537 (194940-228737)   |  0.99 | p50/p99 us rust 138/319 cxx 131/295; recovery rust 2.89s/1.81M rec (1.66 s/M) cxx 2.44s/1.82M rec (1.38 s/M)
deep       10  1024     0 | 471605 (456555-489419)   | 518278 (516961-542598)   |  0.91 | p50/p99 us rust 2104/3964 cxx 1212/2687; cpu us/op rust 1.64 cxx 1.50
deep       10  4096     0 | 540372 (536059-578053)   | 646437 (629511-691448)   |  0.84 | p50/p99 us rust 7253/11327 cxx 3473/6947; cpu us/op rust 1.54 cxx 1.36
tmpfs       3    32     0 | 605544 (593646-647337)   | 496313 (469355-524608)   |  1.22 | p50/p99 us rust 44/116 cxx 43/84; cpu us/op rust 1.73 cxx 2.20
tmpfs       3  1024     0 | 645183 (580477-655672)   | 709324 (595528-755738)   |  0.91 | p50/p99 us rust 1506/2859 cxx 770/2163; cpu us/op rust 1.63 cxx 1.52
recovery    3    32     0 | 209904 (202963-226701)   | 174264 (163278-184833)   |  1.20 | p50/p99 us rust 138/338 cxx 139/385; recovery rust 0.98s/0.73M rec (1.37 s/M) cxx 0.93s/0.62M rec (1.49 s/M)
recovery   30    32     0 | 207476 (197703-216497)   | 187398 (186716-192100)   |  1.11 | p50/p99 us rust 145/313 cxx 131/328; recovery rust 8.35s/6.32M rec (1.33 s/M) cxx 6.81s/5.72M rec (1.19 s/M)
server     10     1     0 | 12950 (12140-13664)      | 9930 (9492-10441)        |  1.30 | p50/p99 us rust 139/311 cxx 172/500
server     10    32     0 | 236932 (219544-238241)   | 254030 (238632-259727)   |  0.93 | p50/p99 us rust 242/623 cxx 213/655
server     10    32    20 | 242017 (235967-244768)   | 254716 (247514-285982)   |  0.95 | p50/p99 us rust 233/655 cxx 250/623
commit mode | create ms | commits/s (min-max) | p50 us | p99 us | max us
4096 fallocate | 3.8 | 11570 (10889-12633) | 78 | 206 | 12197
4096 sparse | 0.4 | 11840 (10017-11869) | 80 | 218 | 7982
4096 zeroed | 78.1 | 19776 (19362-21195) | 42 | 162 | 3295
65536 fallocate | 2.0 | 7203 (7135-8568) | 126 | 395 | 1431
65536 sparse | 0.4 | 7601 (6566-9109) | 121 | 385 | 1138
65536 zeroed | 38.7 | 10935 (10708-12755) | 75 | 266 | 2246
```

## Observations (exploratory)

- Disk-bound rows (depth 1 and 32): within noise except where the C++ group-commit timer dominates (depth 1). These
  rows cannot speak to engine cost.
- Where the sync is not the limit, the C++ engine does more: tmpfs depth 1,024 0.84x (B) and 0.91x (A); deep disk
  0.88x/0.97x (B), 0.91x/0.84x (A). CPU per op: Rust 1.17 vs C++ 1.08 us (B tmpfs 1,024), 1.63 vs 1.52 (A). Rust's
  lock-step loop cannot execute during a flush, and C++ pipelines; how much of the gap is that versus per-op code is
  not separated here.
- tmpfs depth 32 favours Rust (1.71x B, 1.22x A) because the C++ engine still waits for its 50 us timer per group.
- Recovery per million records, rows with at least 0.5 M records: Rust 1.34-1.53 s, C++ 1.25-1.48 s (B; Rust 3-7%
  slower row by row); Rust 1.33-1.66 s, C++ 1.18-1.49 s (A; from 8% faster to 34% slower). With few records (depth 1)
  Rust is faster per record (B 4.37 vs 6.13 s/M), so fixed costs differ too. Run 1's "1.38x slower" mixed in that
  Rust had replayed more records. Not profiled.
- Server path: mixed (B 0.74x, 1.10x, 0.99x; A 1.30x, 0.93x, 0.95x), with very wide ranges on B.
- Segment allocation: zero-filled segments commit about 1.4-3x faster at 4 KiB than sparse or fallocate, and cost
  39-250 ms to prepare per 64 MiB. fallocate is close to sparse.

## Not decided here

Pre-zeroed segments, recovery changes, and the run loop are for a later, authorized slice. Pre-zeroing would also
change what the dm-log-writes job can show about a missing sync, which must be retested, not reasoned about.
