# How long clients wait while checkpoints run, in both engines

Reported for Stage 2 slice C (`docs/RUST_STAGE2_DESIGN.md`); not a gate. `lat.py` starts each server on a new
directory with 2 shards on CPUs 0 and 1. `net_bench` on CPUs 2 and 3 makes 400,000 accounts, then sends 20,000
operations a second for 10 seconds, half reads and half deposits, each at its own time, so that waiting is counted.

- **none:** no checkpoint after the first, empty one.
- **ckpt:** `--checkpoint-s 1`, the default pacing. 11 checkpoints a run, about 0.3 s each, so one runs a quarter of the
  time.
- **unpaced:** the same with `--ckpt-pacing off`.

Deposits, microseconds, median of 3 runs (lowest to highest). The engines take turns; all 18 runs are in `output.txt`.

| Case | Engine | p50 | p95 | p99 | p99.9 | longest |
|---|---|---|---|---|---|---|
| none | C++ | 176 (172-204) | 442 (376-622) | 3,473 (1,572-3,735) | 17,825 (4,128-29,884) | 27,942 (6,122-40,323) |
| none | Rust | 294 (286-294) | 638 (638-753) | 1,998 (1,900-2,883) | 4,456 (4,194-6,684) | 10,736 (8,327-10,841) |
| ckpt | C++ | 221 (217-229) | 1,933 (1,802-2,555) | 13,369 (9,175-22,020) | 33,554 (29,360-75,497) | 42,243 (35,744-91,045) |
| ckpt | Rust | 335 (319-335) | 2,228 (2,162-2,490) | 10,485 (9,437-12,058) | 33,030 (29,360-39,845) | 41,790 (36,023-45,250) |
| unpaced | C++ | 221 (208-221) | 2,162 (2,097-2,162) | 13,631 (13,631-14,155) | 32,505 (31,981-40,894) | 42,334 (39,642-50,901) |
| unpaced | Rust | 352 (344-360) | 2,162 (2,097-2,293) | 8,912 (8,912-9,699) | 27,262 (22,544-35,651) | 41,181 (30,075-46,074) |

**What it shows.** A checkpoint raises the slow end of both engines, and the ranges of the two overlap at p99 and
above. Rust's median is about 115 microseconds longer with and without checkpoints, so that is not the
checkpoint. Pacing makes no difference that these runs can show, in either engine. The likely reason, not
measured: the longest waits come from the parts' writes, which share one disk with the log.

**Limits.** One virtual machine with 4 CPUs and one virtual disk, the client on the same machine, 3 runs. It says nothing
about the R640.
