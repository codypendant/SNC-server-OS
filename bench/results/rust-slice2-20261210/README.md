# Rust shard vs C++ engine, slice 2 benchmark (2026-12-10)

Harness: `rust/bench.py` (`rust/examples/shard_bench.rs`, `rust/examples/segment_bench.rs`). Raw rows: `container.csv`,
`ghvm.csv`. Three reps per cell, engines alternating first/second per rep, fresh data directory per run, medians with
(min-max). One shard, every op durable, no checkpoints, 100,000 accounts, ops = deposits of 1 (and 20% GET_BALANCE
where marked). Numbers describe these two virtual machines only; no hardware claim.

Environments: (A) the cloud dev container, 4 vCPU, ext4 on virtio `/dev/vda`. (B) GitHub-hosted ubuntu-24.04,
4 vCPU AMD EPYC 7763, run 48476714376 at fdf22bf.

What is compared:
- **engine**: Rust `shard_bench` (one thread: issue `depth` ops, one commit, release the replies) vs
  `snc_bench --shards 1 --no-checkpoint` (native runtime, io_uring, `RWF_DSYNC`, group commit timer 50 us), same depth,
  objects and mix. Latency: C++ per op; Rust per batch, which in this lock-step loop is each op's latency.
- **recovery**: the reopen after 3, 10 and 30 s of depth-32 deposits: Rust `Shard::open` (scan of every segment,
  replay, sync of recovered segments, new segment) vs `snc_bench`'s restart (WAL replay with no checkpoint image).
- **server**: `net_bench` closed loop, 2 threads, 10,000 accounts, against `snc_rs_server` and `snc_server --shards 1`.
  This measures the test binary, not the design: thread per connection, one channel, blocking reply writes (D-8), and
  APPLIED replies wait for their batch (D-7).
- **segment**: the WAL's commit pattern (block-aligned O_DIRECT write then fdatasync, sequential through a 64 MiB file)
  on a file made sparse (`ftruncate`, what the Rust writer does), with `fallocate` (what the C++ engine does), or
  written with zeros and synced.

## (B) GitHub-hosted VM

```
section secs depth reads | rust ops/s (min-max) | cxx ops/s (min-max) | ratio | rust p50/p99 us | cxx p50/p99 us | rust rec s | cxx rec s
engine 10 1 0 | 4766 (3954-4879) | 3640 (3192-3757) | 1.31 | 196/390 | 258/459 | 0.49 (0.39-0.49) | 0.46 (0.4-0.47)
engine 10 32 0 | 116830 (112085-128703) | 117480 (115843-117501) | 0.99 | 260/476 | 242/426 | 1.56 (1.48-1.69) | 1.16 (1.14-1.22)
engine 10 32 20 | 120460 (114332-132260) | 99266 (96668-100169) | 1.21 | 253/460 | 344/606 | 1.30 (1.26-1.56) | 0.93 (0.91-0.93)
recovery 3 32 0 | 125543 (115660-126483) | 117629 (116825-118390) | 1.07 | 239/450 | 242/426 | 0.55 (0.53-0.56) | 0.46 (0.45-0.46)
recovery 30 32 0 | 114949 (113136-123691) | 111919 (106513-112148) | 1.03 | 266/485 | 250/467 | 4.14 (4.07-4.47) | 3.00 (2.96-3.1)
server 10 1 0 | 4130 (3774-4274) | 4591 (4425-5277) | 0.90 | 451/770 | 401/737 | - | -
server 10 32 0 | 155510 (155339-161034) | 142144 (132821-144451) | 1.09 | 377/655 | 410/754 | - | -
server 10 32 20 | 158775 (157585-160405) | 170989 (170609-171284) | 0.93 | 369/688 | 418/705 | - | -
commit mode | create ms | commits/s (min-max) | p50 us | p99 us | max us
4096 fallocate | 1.4 | 5255 (5196.0-5321.0) | 178 | 345 | 13828
4096 sparse | 0.2 | 4855 (4853.0-4859.0) | 192 | 379 | 14928
4096 zeroed | 31.9 | 14464 (13525.0-14553.0) | 64 | 136 | 14024
65536 fallocate | 1.4 | 4693 (4658.0-4698.0) | 202 | 384 | 1474
65536 sparse | 0.2 | 4319 (4000.0-4529.0) | 213 | 409 | 10177
65536 zeroed | 31.4 | 6452 (6043.0-10159.0) | 89 | 191 | 31331
```

## (A) Cloud container

```
section secs depth reads | rust ops/s (min-max) | cxx ops/s (min-max) | ratio | rust p50/p99 us | cxx p50/p99 us | rust rec s | cxx rec s
engine 10 1 0 | 10163 (10030-10555) | 6462 (6325-6546) | 1.57 | 90/223 | 143/295 | 1.20 (1.02-1.39) | 0.84 (0.77-0.98)
engine 10 32 0 | 212994 (191589-244542) | 194344 (189161-194574) | 1.10 | 137/333 | 129/311 | 3.47 (2.97-3.73) | 2.58 (2.19-2.8)
engine 10 32 20 | 227099 (220752-229347) | 211496 (202234-222905) | 1.07 | 133/299 | 129/344 | 3.26 (3.02-3.3) | 2.57 (2.38-3.27)
recovery 3 32 0 | 194874 (191714-212494) | 180974 (180572-194666) | 1.08 | 148/360 | 135/352 | 1.21 (0.94-1.38) | 0.92 (0.87-1.23)
recovery 30 32 0 | 198316 (196510-211164) | 189899 (181921-191673) | 1.04 | 148/331 | 135/336 | 8.96 (8.49-10.16) | 7.62 (7.32-8.19)
server 10 1 0 | 12457 (12219-13823) | 9904 (9645-10542) | 1.26 | 139/352 | 176/483 | - | -
server 10 32 0 | 236420 (216613-243896) | 240015 (220550-285769) | 0.99 | 242/590 | 225/672 | - | -
server 10 32 20 | 235025 (230072-259570) | 279577 (265842-288918) | 0.84 | 242/606 | 225/508 | - | -
commit mode | create ms | commits/s (min-max) | p50 us | p99 us | max us
4096 fallocate | 2.6 | 12140 (10334.0-13983.0) | 74 | 199 | 5224
4096 sparse | 0.4 | 9513 (9256.0-11838.0) | 93 | 236 | 12684
4096 zeroed | 163.8 | 20429 (19023.0-20950.0) | 45 | 139 | 2295
65536 fallocate | 2.1 | 6297 (6280.0-6694.0) | 137 | 415 | 2383
65536 sparse | 0.3 | 6949 (6088.0-7741.0) | 129 | 522 | 1518
65536 zeroed | 41.0 | 11837 (11343.0-14984.0) | 73 | 210 | 614
```

The container's Rust `segments` column counts one segment fewer than it wrote (fixed in the harness before run B).

## What the numbers say

- **Engine, depth 32:** the two are within noise of each other: VM B 0.99x deposits only, 1.21x with 20% reads;
  container 1.10x and 1.07x. Both are bound by fdatasync of one group commit; the engine code is not the bottleneck
  at this depth on these disks.
- **Engine, depth 1:** Rust leads (1.31x B, 1.57x A) only because the C++ engine waits for its 50 us group commit
  timer. Container check with `snc_bench --group-commit-us 0`: 10,721 and 9,966 ops/s, the same as Rust's 10,163.
  Not an engine difference.
- **Recovery: Rust is slower.** VM B: 4.14 s vs 3.00 s at 14 segments (1.38x), 1.56 s vs 1.16 s at 5. Container:
  8.96 vs 7.62 s at about 22 segments. Both grow about linearly with segments (B: Rust about 0.29 s per 64 MiB
  segment, C++ about 0.21 s). Not profiled. Suspects (INF): a byte-at-a-time table CRC-32C over every record, reading
  each whole segment into memory, `HashMap` with SipHash, the fsync of every recovered segment at open.
- **Server path:** mixed, within the test binary's limits: B 0.90x (depth 1), 1.09x (depth 32), 0.93x (20% reads);
  A 1.26x, 0.99x, 0.84x. Rust is slower with reads in both environments.
- **Segment allocation:** zero-filled segments commit 2-3x faster at 4 KiB (B 14,464 vs 4,855 sparse vs 5,255
  fallocate commits/s; A 20,429 vs 9,513 vs 12,140), and at 64 KiB 1.5-1.7x. fallocate is close to sparse
  (unwritten extents still change metadata on first write). Cost: 32 ms (B) to 164 ms (A) to zero one 64 MiB
  segment, which must not happen on the commit path.

## Not decided here

- Whether to pre-zero segments ahead of need. It would also change what the dm-log-writes job can show: on a
  pre-written segment a missing sync no longer loses the block allocation, so the job's missing-sync detection
  (PR 254) would rest on the device cache model alone. Measure in the shard bench before adopting.
- Recovery speed: profile before changing anything.
