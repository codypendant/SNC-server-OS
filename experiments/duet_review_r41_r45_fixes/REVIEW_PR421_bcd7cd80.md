# Duet adversarial review: #421 at bcd7cd80 (AFR-R-49 late WAL write after reap)

Verdict: FINDINGS. The core claim holds, with one part weakened and one fix lever added.

- Baseline: main 3688368c. #421's src matches main.
- Box: kernel 6.18.44, ext4, 4 CPUs.
- My controls are in pr421/.

## 1. Kernel reading: CONFIRMED by source (v6.8 and v6.18, torvalds/linux)

- do_exit calls io_uring_files_cancel(), which is __io_uring_cancel(false): v6.8 exit.c:829, v6.18 exit.c:912.
- io_uring_cancel_generic breaks once tctx_inflight(tctx, tracked=true) is 0 (v6.18 io_uring.c:3277).
- inflight_tracked rises only in io_req_track_inflight(). That is called only when the request's file is an io_uring file (v6.8 :2045, v6.18 :2024). I found no other callers in rw.c, uring_cmd.c, poll.c, msg_ring.c, net.c, timeout.c, cancel.c, io-wq.c or tctx.c (v6.18).
- io_uring_release -> io_ring_ctx_wait_and_kill only queue_work()s io_ring_exit_work and does not wait (v6.18 :3091-3121).

So a write to a WAL segment is not waited for at exit. I agree with Fable's reading.

## 2. Late write after reap: CONFIRMED by rerun, plus a control Fable lacked

All runs are 100 trials each, under a parallel `dd oflag=direct conv=fsync` load:

| Run | Result |
|---|---|
| late (fallocated file) | 6/100 changed after reap |
| late_written (pre-written zeros) | 4/100 |
| sync_control (mine: same harness, plain pwrite O_DIRECT\|O_DSYNC, no io_uring) | 0/100 |

The control rules out the harness or ext4 extent conversion alone as the cause, so the late write is specific to io_uring.

## 3. Constructed WAL state (4a): CONFIRMED, reproduced exactly

- late_wal_state at main's engine prints: recovery 10 records; catch-up 1..13 ok=1 with LSN 11..13 at 72 bytes (the dead writer's) instead of 112 (acked); restart scan "WAL gap before segment (spec C4)".
- CONFIRMED by reading storage.cpp:
  - WalStream unlinks the segment named next_lsn and opens O_EXCL (667-700), so P is never written again.
  - read_stream_range skips a segment only when the next one starts <= next (612), so P's late L.. records come first.

Limits:
- This is a constructed state, not a run of SNC. The silent divergence needs four things together:
  1. a same-node restart inside the late-write window;
  2. a new ack at L or later;
  3. a standby that is behind L catching up from this node's disk;
  4. all of this before the primary's next restart, which would fail closed.
  INFERRED: possible, but it needs all four.
- UNRESOLVED: I couldn't tie the CI failure to this. test_crash at main under the same dd load passed 133 of 133 runs here. The CI cause stays HYPOTHESIS. It fits, but I didn't see it.

## 4. Checkpoint parts (4b): HYPOTHESIS weakened, INFERRED likely not reachable on ext4

- CONFIRMED by reading: shard.cpp:2498 opens parts O_WRONLY|O_CREAT|O_TRUNC with no O_DIRECT, so part writes go through the page cache. There's no fcntl to add O_DIRECT anywhere in src.
- INFERRED (kernel semantics):
  - A buffered io_uring write copies into the page cache either inline at submit or in an io-wq worker. io-wq workers are threads of the task (create_io_thread uses CLONE_THREAD), so the reap waits for them.
  - A buffered late write therefore can't change what the new process sees after the reap.
  - Truncation waits for writeback of the pages it drops.
- Even for O_DIRECT: ext4_setattr calls inode_dio_wait() on a shrinking truncate (v6.18 fs/ext4/inode.c:5930). So the O_TRUNC of a reused part waits for the dead writer's DIO.
- CONFIRMED-RUN (trunc_overwrite.c): the dead child writes the pattern via io_uring RWF_DSYNC, then the parent truncates and rewrites, waits 300 ms and counts dead-pattern blocks.
  - Buffered dead writer: 0/60.
  - O_DIRECT dead writer: 0/60.
  - At about a 5% late rate, 0/60 by chance alone is about 5% likely, so this backs the reading but doesn't prove it.
- Other filesystems are not checked. XFS also waits for DIO in setattr (by memory, not checked here).

## 5. Fix lever not in section 5 (INFERRED, untested)

- The same inode_dio_wait() gives a narrow fix for 4a on ext4: on recovery, ftruncate P (the segment recovery ends in) to its recovered end before acking anything at L.
- P is fallocated to segment size, so that is a shrink. ext4 waits for every DIO in flight on P, the dead process's async write included: async DIO holds i_dio_count until completion. A late write that lands first is cut off by the truncate.
- Caveats:
  - Filesystem-specific.
  - A same-size truncate doesn't wait.
  - Only the inode being truncated is covered.
  - Needs a test with a delayed device before relying on it.
- Fable's "register the lock fd in the ring" idea is filesystem-independent: io_ring_exit_work drops ring refs after all requests complete. That is INFERRED and also untested.

## 6. Scope gaps for Fable

- io-wq: a WAL write punted to io-wq and blocked in the filesystem is waited for (Fable's INF). I agree by the CLONE_THREAD argument, not by test.
- The buffered WAL fallback (when the filesystem refuses O_DIRECT) is INFERRED immune, by the same page-cache argument.
