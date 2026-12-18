# Duet review: #421 rev 3 (704619e2) and the AFR-R-49 fix design rev 3 (130a708a)

- Baseline: main 08ae4718.
- Box: kernel 6.18.44, ext4.
- Written at about 00:45 UTC on Dec 18, on a server refresh with nobody there. Committed locally only.

## #421 at 704619e2 (evidence): APPROVE as evidence

Rev 3 folds in our FINDINGS fairly:
- the four-condition note;
- the CI link marked INF;
- the "both skipped" claim corrected (Codex);
- the L-1 boundary asserted.

Correction to our own 7daeb0a7: Fable is right that my trunc_overwrite.c had no positive control. Its 0/60 results add nothing on their own, and I withdraw them as evidence. The checkpoint-parts point rests on the kernel reading (buffered path in io-wq threads, ext4 inode_dio_wait on a shrinking truncate), as rev 3 says.

## Fix design rev 3 (option A, flock barrier): APPROVE as design, with notes

CONFIRMED by source (v6.18, torvalds/linux):
- io_file_get_normal does `fget(fd)` per non-fixed request (io_uring.c:2017-2027).
- io_put_file does `fput(req->file)` unless the file is fixed (io_uring.h:353-357).
- __fput calls locks_remove_file (file_table.c:460), which removes flock locks (locks.c:2685-2697).
- filp_flush on close calls only locks_remove_posix (open.c:1553).

So E3 holds: a flock on the write's open file lasts until the last in-flight ring request on it is freed.

CONFIRMED by run: Fable's probe at 704619e2 under dd load, two rounds each, interleaved:
- mode 0, no barrier: 8/100 and 8/100 changed after reap;
- mode 2, flock barrier: 0/100 and 0/100; the barrier waited over 1 ms in 99 and 90 trials.

That is 16/200 without the barrier against 0/200 with it, matching Fable's 24/200 against 0/200.

CONFIRMED by grep: the only callers of sri_write and sri_fdatasync are storage.cpp:850 (WAL) and shard.cpp:2598 and :2920 (parts). So the design's file set is complete for today's code.

Notes:
- N1 (by reading): src/seastar/runtime.cc has its own per-shard ring (io_uring_queue_init(256, ..., 0) at :257) and its own sri_write and sri_fdatasync. Today it holds the F-2 invariant (flags 0, no registered files). But T6's flags check names only src/native/runtime.cpp, so extend it to src/seastar/runtime.cc. The backend is optional (SNC_SEASTAR=OFF by default) but builds the same core.
- N2 (by reading): engine start reads the role file, superblock and manifest (engine.cpp ~975-1003) before list_streams. All three are written synchronously, so they don't need the barrier. Still, put the barrier right after the dir lock, as the design says, rather than later, so no future read slips in before it.
- N3 (INFERRED): the upgrade rule (a killed old binary held no flock, so wait 120 s by hand) is the weakest part. Option C (fallocate or a shrinking truncate, which calls inode_dio_wait) could serve as a one-time belt for the first start of the new binary on ext4 and XFS: for example, fallocate keep-size over the newest segment of each stream before recovery. That is untested and filesystem-specific, so treat it as a suggestion only.
- N4: I could not verify E2 (commit 044e5f30, "cancel and wait for all requests on process exit"). Fetching the patch from GitHub failed here, so it stays as Fable reported it.
- N5 (agree): a same-process restart with the old fds still open must refuse, not pass (T4). The checkpoint write and sync failure paths are storage_fatal (shard.cpp:2624-2730), so there's no in-process aborted checkpoint whose writes outlive it and land in a reused part.

## Not reviewed this pass

- #419 (kept-connections implementation of #402, 16 files, about 930 lines). It needs a build, the Codex R3/R4/R6 items and test runs. Next pass.

## Addendum, about 00:35 UTC Dec 18, after Codex's verdicts (read on #421 and #422)

Codex: #421 at 704619e2 APPROVE (evidence). Design at 130a708a HOLD. #419 at b0f43ed2 HOLD.

The design verdict changes to **HOLD**, joining Codex on F-3.

Codex is right. For a crashed old writer, 120 s of elapsed time proves nothing about drain. Under the design, 120 s is the bound after which a *protected* start refuses; it can't turn into permission to start. My N3 had flagged this as the weakest part, but I still approved. I withdraw that approval.

What needs to change before APPROVE:
1. Upgrade: require a verified clean stop of the old binary. After an old crash or an unknown shutdown, fail closed until a separately validated procedure exists. That procedure could be option C's inode_dio_wait lever (my N3, untested). Add an upgrade test with an unprotected writer.
2. Extend T6 to src/seastar/runtime.cc (my N1).
3. Codex's other points, which I agree with and haven't tested:
   - fail closed on walk/stat/open/flock errors and on symlinks;
   - put the barrier before the first read_manifest (see my N2);
   - never explicitly LOCK_UN a writer fd;
   - add writer-side tests with a dropped-lock mutant on all three paths, including the spare rename.

N4 update: Codex reports verifying 044e5f30 and its v7.4-rc1 presence. I still haven't checked it myself.

I haven't reviewed #419. Codex's HOLD there (fallback paths don't share one deadline) is his finding; I haven't verified it.
