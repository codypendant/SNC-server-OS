# AFR-R-49: a killed process's WAL write can land after it is reaped (evidence, rev 3)

Found from test_crash, CI run 50173242519 job 154726598261 (PR #415 head e568b99):
"WAL gap before segment (spec C4): /tmp/snc-crash-HiKYbt/wal/s002/0000000000000db8.wal".
Labels: FACT-SRC (our code), FACT-EXT (other primary source), FACT-RUN (run here), INF, HYP.

## 1. Not caused by our recent slices
- FACT-SRC: the gap check and SegmentWalk date from history root 1f9bfd32 (2026-12-14). #367 made an
  unreadable segment fatal; #382 changed only non-canonical name parsing; #387 splits reads only when a stop
  callback is given (scan_stream passes none).
- FACT-SRC: #415's code acts only when a segment named <= from_lsn follows the one scanned, or at reclaim.
  test_crash never calls checkpoint(); its one checkpoint is round 0's fresh one (start LSN 1), and each
  round replays from LSN 1 (14096, 38126, ... records). So test_crash runs main's path.
- FACT-RUN: none of 74 failed "ci" runs since 2026-11-13 shows "WAL gap" or a test_crash failure.
- One occurrence only: run 50173242519 attempt 1, job "build + fast tests". Its TLS job failed on test_s1
  (both attempts) and test_health (attempt 2), never test_crash; the fast job passed on rerun.
- UNRESOLVED: that the CI failure IS this mechanism is INF. Hosted repeats of test_crash on main 08ae4718
  and #415 e568b99, with and without dd load, are running (diag run 50186956679). Duet: main 133/133 under load.

## 2. Kernel: exit does not wait for ordinary io_uring writes (FACT-EXT)
Linux v6.18 (this box: 6.18.44) and v6.8 read from torvalds/linux:
- kernel/exit.c do_exit calls io_uring_files_cancel() (v6.18 line 912, v6.8 line 829), which is
  __io_uring_cancel(false) (include/linux/io_uring.h).
- io_uring/io_uring.c io_uring_cancel_generic(cancel_all=false): the loop breaks as soon as
  tctx_inflight(tctx, tracked=true) is 0, i.e. atomic inflight_tracked.
- inflight_tracked is raised only by io_req_track_inflight(), called from io_file_get_normal() only when
  the request's file is itself an io_uring file ("io_is_uring_fops(file)"). A write to a WAL segment is
  never tracked, so exit does not wait for it.
- The ring fd's release, io_ring_ctx_wait_and_kill(), only queue_work()s io_ring_exit_work (iou_wq in
  6.18, system_unbound_wq in 6.8). The task finishes exiting and can be reaped while that work, and any bio
  already submitted, are still pending.
- SNC's ring (src/native/runtime.cpp:514 io_uring_queue_init(256, &ring, 0); writes via
  io_uring_prep_writev2 with RWF_DSYNC, sri_write): no SQPOLL, no shared ring, no registered files. None of
  that would change the above: a non-tracked request is not waited for either way. An io-wq worker is a
  thread of the task, so a write punted to io-wq and blocked in the filesystem is waited for by the reap
  (INF); a bio already in the block layer is not.
- Codex (PR 421 review) read the same logic in v7.0 and stable 7.3.9 (7.x: io_uring/cancel.c). Not run there.
- The runner kernel version is not in the CI log (Ubuntu 24.04 image 20261129.29.1). v6.8 and v6.18 have
  the same logic, so INF: the runner does too.

## 3. Experiment (FACT-RUN, this box: kernel 6.18.44, ext4 on /dev/vda, see raw/)
late_write_after_reap.c DIR MODE TRIALS: a child overwrites a 64 MiB file in 256 KiB io_uring writev2
O_DIRECT+RWF_DSYNC writes, one at a time, checking every submit and CQE result. The parent SIGKILLs it 2-31 ms
in, checks kill(), waitpid() and that the child died of SIGKILL, then counts non-zero 4 KiB blocks with two
complete O_DIRECT reads 300 ms apart (any read error or short file aborts). Private per-run directory.
MODE 0: fallocated (unwritten extents, as WAL segments); MODE 1: fully pre-written (written extents).
- rev 3, parallel `dd oflag=direct conv=fsync` load: mode 0 6/100, mode 1 7/100 changed after reap
  (raw/raw-ddload.txt). Same probes without load: 0/100 and 0/100 (raw/raw-noload.txt).
- rev 2 (unhardened probe): 11/100 and 3/100 under load; 6/100 and 2/100 in one later run without load.
- Duet (review of PR 421): 6/100 and 4/100 under load; a plain pwrite O_DIRECT|O_DSYNC child 0/100, so the
  effect is specific to the io_uring path.
Not tried: the runner itself, other kernels or filesystems.

## 4. What a late write can do to SNC
Which writes can be late (FACT-SRC): only those through sri_write's ring: WAL flushes (WalStream,
primary and standby alike, append and append_raw) and checkpoint part chunks (shard.cpp, S3 dsync window).
The superblock, manifest, history, role, lease authority, links generation and seed files use synchronous
writes (write_all_sync or plain write + fsync); INF: a killed thread finishes those before the reap.

### 4a. WAL (FACT-SRC + FACT-RUN with a constructed state)
Recovery never writes into an existing segment. WalStream's constructor unlinks the segment named next_lsn
and creates it O_EXCL (storage.cpp, WalStream::WalStream, open_segment), and the spare preparer unlinks a
leftover spare. So a late write either lands in an unlinked inode (harmless) or extends segment P, the one
the dead process was flushing, with its unacknowledged records L..M after the new process recovered P as
ending at L-1 and started acking L.. in a new segment L.

late_wal_state.cpp builds exactly that state (P = 1..10 seen at recovery, new segment 11 with acked 11..13,
then the late 11..15 written into P), and exits non-zero if any observation below differs:
- restart scan: "WAL gap before segment ...000b.wal", the CI message. Fail closed.
- catch-up read_stream_range from 1 and from 10: ok=1 and delivers LSN 11..13 from P, the dead process's records
  (72-byte) instead of the acked ones (112-byte). **A standby catching up across L would apply records
  that were never acknowledged and miss acknowledged ones: silent divergence.** It stays hidden until that
  standby is promoted, while the primary itself refuses its next restart.
  Why (FACT-SRC): read_stream_range skips a segment only when the next segment starts at or below `next`,
  then takes records with lsn == next from the segment it is in, so P's late L.. come first.
- Boundary (Codex): from 11 it delivers the acked records. A start at L-1 is real: the sender may back up
  one record to check the tail CRC (Sender::position_at/start_disk), so a matching L-1 cannot protect L.
- Not yet shown with real processes (standby catch-up, restart, promotion asserting payload identity):
  that belongs in the fix's regression test.
- Duet: the divergence needs four things together: a same-node restart inside the window, a new ack at L
  or later, a lagging standby catching up from disk across L, all before the primary's next restart.
- The primary's own recovery can't prefer P's late records over segment L's: scan order is by name, P is
  read only if not covered, and then the next segment read is L (or one after it); P's end M+1 > L
  gives the gap refusal. A checkpoint starting at L skips P but still reads segment L (correction from Codex; rev 2 said both). Argument from scan_stream,
  not a proof of every path.

### 4b. Checkpoint parts (rev 2 HYP; now a counter-argument, not a proof)
FACT-SRC: seq = active_ckpt + 1, so an uncommitted part path is reused, opened O_WRONLY|O_CREAT|O_TRUNC
(shard.cpp ~2498), without O_DIRECT: part writes are buffered.
FACT-EXT (v6.18): io_uring/rw.c io_write punts a buffered write to io-wq unless the file has
FOP_BUFFER_WASYNC; ext4's file_operations lack it (fs/ext4/file.c), and ext4_buffered_write_iter refuses
IOCB_NOWAIT anyway; io-wq
workers are created by create_io_thread with CLONE_THREAD (kernel/fork.c); wait does not reap a group leader
while it has threads (kernel/exit.c, delay_group_leader). So the copy into the page cache, and the DSYNC
flush, finish or stop before waitpid returns; what stays is dirty page-cache state, which every later reader
sees and which truncation discards. Also ext4_setattr runs inode_dio_wait on a shrinking truncate
(fs/ext4/inode.c), so O_TRUNC of a non-empty part would drain even an O_DIRECT write.
FACT-RUN (reuse_after_reap.c, under load): buffered child then O_TRUNC rewrite 0/100; buffered child then
overwrite 0/100. WEAK: the positive control (O_DIRECT child, parent overwrites without truncate) also gave
0/100 and the no-rewrite detector 1/100, because a late write must land after the new write to show, which
needs device reordering. So the zeros say little; the argument rests on the kernel reading.
INF: not reachable on ext4/6.18 as SNC writes parts today. Would change if parts were written O_DIRECT
without a shrinking truncate, or on a filesystem whose buffered path completes outside the thread group.

## 5. Not done
- A deterministic in-SNC reproducer of the whole chain (needs delaying the dead process's I/O, e.g. a
  dm-delay device, or an fault hook).
- Prior art: how other io_uring/AIO users (PostgreSQL AIO, databases using O_DIRECT) make sure a dead
  process's I/O has drained before recovery. To do before any fix design.
- Fix directions, untested and not reviewed: hold the data-dir lock until the ring is gone (e.g. register
  the lock fd in each ring so it is released only by io_ring_exit_work); or recovery fsyncs and settles
  before reusing anything; and never reuse a checkpoint part inode (unlink before create, as WAL segments do).

- Drain levers seen in the source, untested as fixes: ext4 and XFS fallocate() call inode_dio_wait for
  every mode (fs/ext4/extents.c ext4_fallocate, fs/xfs/xfs_file.c __xfs_file_fallocate); ext4 shrinking
  truncate does too, a same-size truncate does not. Duet suggests truncating P to its recovered end before
  acking at L. These are filesystem behaviour, not a documented contract.

Run: `experiments/wal_gap_late_write/run.sh BUILD_DIR [TRIALS]` prints kernel and filesystem and runs every
probe; keep its stdout as the raw record. raw/ holds rev 3's two runs.
