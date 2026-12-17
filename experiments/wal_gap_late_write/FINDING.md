# AFR-R-49: a killed process's WAL write can land after it is reaped (evidence, rev 2)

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
- The runner kernel version is not in the CI log (Ubuntu 24.04 image 20261129.29.1). v6.8 and v6.18 have
  the same logic, so INF: the runner does too.

## 3. Experiment (FACT-RUN, this box, kernel 6.18.44, ext4)
late_write_after_reap.c: a child writes a 64 MiB file in 256 KiB io_uring writev2 O_DIRECT+RWF_DSYNC writes,
one at a time. The parent SIGKILLs it 2-31 ms in, waitpid()s, counts non-zero 4 KiB blocks with O_DIRECT
reads (no page cache), sleeps 300 ms, counts again. The child is single-threaded, forks nothing and
nothing else holds the ring.
- fallocated (unwritten-extent) file, idle disk: 0/60 changed (buffered reads, first version).
- fallocated, O_DIRECT reads, a parallel `dd oflag=direct conv=fsync` load: 11/100 changed after the reap
  (e.g. 0 -> 64 blocks, 576 -> 640: exactly one 256 KiB write landed late).
- file pre-written with zeros (no unwritten extents, so not just ext4's deferred extent conversion),
  same load: 3/100 changed (late_write_after_reap_written_extents.c).
Not tried: the runner itself.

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
then the late 11..15 written into P):
- restart scan: "WAL gap before segment ...000b.wal", the CI message. Fail closed.
- catch-up read_stream_range(1..13): ok=1 and delivers LSN 11..13 from P, the dead process's records
  (72-byte) instead of the acked ones (112-byte). **A standby catching up across L would apply records
  that were never acknowledged and miss acknowledged ones: silent divergence.** It stays hidden until that
  standby is promoted, while the primary itself refuses its next restart.
  Why (FACT-SRC): read_stream_range skips a segment only when the next segment starts at or below `next`,
  then takes records with lsn == next from the segment it is in, so P's late L.. come first.
- The primary's own recovery can't prefer P's late records over segment L's: scan order is by name, P is
  read only if not covered, and then the next segment read is L (or one after it); P's end M+1 > L
  gives the gap refusal. If a checkpoint covers L, P and L are both skipped. Argument from scan_stream,
  not a proof of every path.

### 4b. Checkpoint parts (HYP, not run)
FACT-SRC: a checkpoint uses seq = active_ckpt + 1 (engine.cpp checkpoint()), so a checkpoint the dead
process left uncommitted is reused by the new process's next checkpoint; the part is opened
O_WRONLY|O_CREAT|O_TRUNC on the same path (shard.cpp ~2498), i.e. the same inode, which the dead process's
ring may still write. scan_part checks each record's CRC and type; the manifest holds per-part object and
byte counts, not a checksum. HYP: a late chunk from the old snapshot lands over the new part after the new
process wrote that offset. With fixed-size objects in the same order (e.g. accounts) record boundaries can
line up, giving valid records with older images: if that checkpoint commits and reclaims the WAL below it,
acknowledged updates are lost silently. With unaligned boundaries: "corrupt checkpoint part" at the next
start, after the WAL below it is gone. Needs the new process to checkpoint within the late-write window
(e.g. a startup checkpoint after a remap or hole). Not reproduced.

## 5. Not done
- A deterministic in-SNC reproducer of the whole chain (needs delaying the dead process's I/O, e.g. a
  dm-delay device, or an fault hook).
- Prior art: how other io_uring/AIO users (PostgreSQL AIO, databases using O_DIRECT) make sure a dead
  process's I/O has drained before recovery. To do before any fix design.
- Fix directions, untested and not reviewed: hold the data-dir lock until the ring is gone (e.g. register
  the lock fd in each ring so it is released only by io_ring_exit_work); or recovery fsyncs and settles
  before reusing anything; and never reuse a checkpoint part inode (unlink before create, as WAL segments do).

Rerun 2026-12-17 23:45 UTC on this container, no disk load, via run.sh: 6/100 and 2/100 trials changed after reap;
late_wal_state output identical to the above (FACT-RUN). `experiments/wal_gap_late_write/run.sh BUILD_DIR` builds and runs all three.
