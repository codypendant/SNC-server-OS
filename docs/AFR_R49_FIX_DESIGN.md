# AFR-R-49 fix design: a restart must not read a file that a dead process can still write (rev 5)

Status: approved by cody 2026-12-18 (docs/handoff/AFR_R49_Owner_Decision.md); built as section 10 describes.
Evidence: experiments/wal_gap_late_write/FINDING.md (PR #421).
Rev 5 answers Codex's hold on rev 4 (comment 7826274258), which concerns the scope of 4.4's attestation:
- adoption needs a verified drain, which in practice means a kernel reboot after the last unfenced writer
  (Rule Q);
- integrity is separate (Rule I: recovery check plus whole-node reseed of suspect standbys), with what
  can't be detected stated;
- T9 now includes the A/B/C case;
- rollback is prohibited.

Rev 4 answered the PR #422 holds from Codex (docs/handoff/PR422_Codex_Review.md) and Duet (3bcafe0), which
the coordinator joins:
- no success on elapsed time: the io_fence marker, a refusal, and an operator attestation (section 4.4);
- fail closed on every walk error and on symlinks;
- the barrier comes before the first read_manifest;
- the writer never calls LOCK_UN;
- writer-side tests on all three paths, with mutants;
- T6 also covers seastar.
Rev 3 folded in the coordinator's review of rev 2 (F-1..F-5).
- The rule now covers checkpoint parts (F-1).
- The fd invariant has a guard (F-2).
- The upgrade rule is stated (F-3).
- Walked paths are listed (F-4).
- The closure claim is limited (F-5).
Labels: FACT-SRC (our code); FACT-EXT, marked "read" when I read the source myself and "reported" when the
source says so and I did not check; FACT-RUN (run here); INF; HYP.

## 1. Problem
A SIGKILLed SNC process's io_uring O_DIRECT WAL write can land after waitpid() returns (FINDING 2-3). A
restart that reads segment P before that write lands then does one of two things (FINDING 4a):
- refuses its next restart ("WAL gap");
- gives a lagging standby the dead process's unacknowledged records in place of acknowledged ones.

Requirement: before recovery reads any file, every write a dead incarnation submitted to that file has
finished, or the restart refuses.

The rule (F-1) has no exceptions: every file a ring writes is flocked by its writer, and the restart
barrier covers every such file.

FACT-SRC: only two call sites hand a file to the ring.
- sri_write: WAL flush (storage.cpp ~865) and checkpoint part chunks (shard.cpp ~2598).
- sri_fdatasync: parts (shard.cpp ~2920).

So "ring-written files" means:
- WAL segments, `wal/sNNN/<hex16>.wal`;
- spares, `wal/sNNN/spare.tmp` (spare_path = stream_dir + "/spare.tmp", storage.cpp:897);
- checkpoint parts, under `ckpt/<hex16 seq>/` (ckpt_dir, part_path, storage.cpp:132-137).

## 2. Primary sources
- **E1, YDB.** Evgenii Ivanov, "Is there I/O after death? What happens to io_uring when a process dies",
  2026-09.
  https://blog.ydb.tech/is-there-i-o-after-death-what-happens-to-io-uring-when-a-process-dies-92c65354873f
  - Reported (Linux 6.6.79, raw NVMe, O_DIRECT, dm-delay): plain io_uring writes land after waitpid;
    SQPOLL and native AIO wait at teardown.
  - Reported, the barrier: the writer flocks its own write fd LOCK_EX, and the successor opens the file
    separately and flocks it. The lock lasted until the delayed writes completed: reap at +1003 ms,
    lock acquired at +3189 ms.
  - The author's caveats: one kernel, raw block device only, source reading partly AI-assisted.
- **E2, kernel fix.** Read: commit 044e5f30b3e0efe96dac1b75e15621bfbdb0a767 (Jens Axboe, 2026-09-28),
  "io_uring/cancel: cancel and wait for all requests on process exit".
  - On a whole-thread-group exit, io_uring_cancel_generic now waits for all in-flight requests
    (io_uring/cancel.c: io_task_group_exiting, tctx_inflight_exit, io_tctx_cancel_done).
  - Read with git merge-base: in v7.4-rc1, not in v7.3. Stable backports not checked; Codex read stable
    7.3.9 and found the old logic there.
- **E3, why the lock outlives the process.** Read, v6.18:
  - io_uring/io_uring.c io_file_get_normal takes fget(fd) for each non-fixed request's file;
  - io_uring/io_uring.h io_put_file does fput(req->file) when the request is freed after completion;
  - fs/file_table.c __fput, which runs on the last reference, calls locks_remove_file, which calls
    locks_remove_flock (fs/locks.c);
  - process exit's filp_close/filp_flush calls only locks_remove_posix (fs/open.c).
  - INF: a flock on the write's open file is released only after the last in-flight request on it is freed.
  - flock(2) documents the per-open-file part; the request-holds-a-reference part is kernel-internal.
- **E4.** Jens Axboe, LKML 2023-11-07, "Re: Regression in io_uring, leading to data corruption":
  the application must wait for its own pending writes.
  https://lore.kernel.org/all/727263b4-2f8c-44bf-b7b8-5a936718df76@kernel.dk/
- **Our durability contract** already lists NFS and network filesystems, tmpfs, overlayfs and btrfs as
  unsupported "by statement; not tested" (docs/AFR_001_DURABILITY_CONTRACT.md:315).

## 3. Options
FACT-RUN on 6.18.44, ext4, under dd load; raw output in experiments/wal_gap_late_write/raw/.

| Option | Result | Decision |
|---|---|---|
| A. flock each ring-written fd, plus a start barrier | 0/200 changed after the barrier vs 24/200 without; barrier waited over 1 ms in 185/200 (mostly 15-25 ms) | chosen |
| B. data-dir lock registered as a fixed file in every ring | 0/200 vs 20/200 | no: the dir lock is LOCK_NB, so a restart after a kill would be refused as "in use" instead of waiting; rings outlive an in-process Engine stop |
| C. inode DIO drain (fallocate or shrinking truncate; inode_dio_wait in ext4_fallocate, __xfs_file_fallocate, ext4_setattr) | not shown (probe insensitive) | no: ext4 and XFS only, O_DIRECT only |
| D. never reuse names or inodes | - | no: the late write extends P, which recovery must read |
| E. require a kernel with E2 | - | no released kernel has it |

## 4. Proposal (A)
1. Writer: flock(fd, LOCK_EX) right after the open, before any write.
   - Three places: WalStream::open_segment, SegmentPreparer::prepare (spare.tmp), and
     Shard::begin_checkpoint's part open (shard.cpp ~2498).
   - A flock failure is storage_fatal.
   - take_spare's rename keeps the same open file, so the lock follows it.
   - The part is opened O_TRUNC before its flock. That is safe because the barrier has already drained
     every dead writer by then; the part is opened only while serving.
2. Barrier (engine.cpp start).
   - When: right after the data-dir lock (~969-974), before anything else reads the directory. That is
     before read_role, before the --cluster remap check's read_superblock/read_manifest at ~1003, and
     before list_streams (~1026) and the scans (~1186).
   - What (F-4): every entry directly in `wal/`, `wal/s*/`, `ckpt/` and `ckpt/*/`.
   - Fail closed (storage_fatal, naming the path) on:
     - any opendir, readdir, lstat or open error;
     - a symlink at any level (wal, wal/sNNN, ckpt, ckpt/<seq>, or a file);
     - any entry that is not a directory where a directory is expected, or not a regular file where a
       file is expected.
     - lstat comes before open, so a FIFO is never opened. Name checks (R-38, R-47) stay where they are.
   - Lock: open O_RDONLY|O_NOFOLLOW|O_CLOEXEC, flock LOCK_EX|LOCK_NB, close once taken.
     - EWOULDBLOCK: retry every 10 ms. EINTR: retry. Any other flock error is fatal.
   - Bound: 120 s of lock retries in total, summed over all files; the walk and opens don't count.
     - Past it: storage_fatal "file still locked after 120 s: <path>; an earlier process's I/O has not
       finished".
     - A refusal; elapsed time never turns into success.
3. Invariant (F-2): the lock lives as long as the dead process's I/O only because each ring request
   takes its own reference to the open file (E3). This needs:
   - non-fixed fds, i.e. no io_uring_register_files;
   - a ring private to the process, never inherited across fork or shared;
   - no IORING_SETUP_SQPOLL / ATTACH_WQ.

   What a change would do:
   - Registered files: the request takes no fget. The lock is held by the ring's file table instead,
     until ring teardown. Mode 3 of the probe saw that hold (0/200), but it was not tested with fds
     that are both registered and flocked, and unregistering while I/O is in flight would break it.
   - A ring shared with another process: that process keeps the requests' references, and the barrier
     waits for it or refuses (safe).
   - SQPOLL: teardown waits for requests (E1, reported).

   - The writer never calls flock(LOCK_UN). Its lock ends only with the open file's last reference,
     which is what ties it to in-flight I/O.

   Guard: the test T6 below fails if runtime.cpp's ring setup gains flags, register_files, or shared-ring
   attach. Any change to it must revisit this section.
4. io_fence: telling a lock-holding last writer from an unknown one (F-3, rev 4).
   - State: a new file `DIR/io_fence`, holding 8 bytes "SNCIOF01" plus a crc32c.
     - Written once, synchronously: tmp, fsync, rename, dir fsync, the same way as links_generation.
     - Meaning: every writer of this directory since the file exists holds the writer flocks above.
     - It is never removed or rewritten by SNC.
   - Format: superblock, manifest, WAL, parts and the wire are unchanged. It is a new file in the
     directory, next to role, lease_authority and links_generation.
     - FLAG FOR CODY: this adds a file to the on-disk layout.
     - D-06 (storage-format direction) is conditionally accepted, not frozen, and does not list the
       directory's auxiliary files. I read this as no change to a frozen format. Cody's yes is asked
       anyway, with the design.
   - Decision at start, after the dir lock and before the barrier. It reads only directory listings and
     io_fence itself, none of the data files (Duet N2).
     - a. io_fence valid: run the barrier, proceed.
     - b. io_fence present but unreadable or invalid: storage_fatal.
     - c. io_fence absent, and nothing under wal/ or ckpt/ (a new or empty directory, or one a seed is
       about to fill): write io_fence, then proceed. Seed writes are synchronous.
     - d. io_fence absent and data present: the last writer was a binary without flocks, and nothing on
       disk says whether it stopped cleanly. Refuse: storage_fatal "this data directory was last written
       by a binary without I/O fencing (AFR-R-49); start once with --io-fence-adopt after confirming
       the machine's kernel has rebooted since its last process ran (Rule Q)".
       - No wait, however long, changes this.
   - Operator path past (d) (rev 5). This is about quiescence only: no unfenced process that ever
     wrote this directory may still have I/O outstanding.
     - A clean exit of the last process is not enough. Counterexample (Codex): unfenced A dies with a
       write in flight; unfenced B starts and stops cleanly before A's write lands.
     - **RULE Q (needs cody's yes):** adopt only after the machine's kernel has rebooted since the
       last unfenced writer of this directory ran. A container restart is not a reboot (Duet N1). That is the one drain an operator can verify; a reboot ends every
       in-flight request.
     - Not accepted, named for completeness (INF, untested): `/sys/block/<dev>/inflight` reading `0 0` on
       a data device dedicated to SNC, with SNC stopped. Block-layer requests of a dead process are
       counted there, but shared devices and stacked devices make it hard to read correctly.
     - Unknown history: reboot. A flag cannot infer history; `--io-fence-adopt` only records the
       operator's attestation of Rule Q (a startup log line). It writes io_fence, runs the barrier and
       proceeds. Later starts don't need it, and on a directory that already has io_fence it changes
       nothing.
   - Integrity is separate; the flag does not grant it. It matters if the directory was ever restarted
     unfenced after an unclean stop, or its history is unknown.
     - **RULE I (needs cody's yes):**
       - (a) The primary's own recovery is the check that exists: it either refuses with "WAL gap"
         (FINDING 4a) or passes.
       - (b) Every standby that caught up from this node across such a restart is suspect and gets a
         whole-node reseed (OD-13) before it is trusted or promoted.
     - What cannot be detected:
       - a standby that already applied the dead writer's unacknowledged records in place of acked ones
         shows no error anywhere; SNC has no cross-node record comparison;
       - a passing primary recovery does not prove that no standby diverged;
       - a late write that landed before recovery read the file looks like an ordinary durable tail.
         That one is harmless (unacked records may survive a crash).
   - **Rollback: PROHIBITED (needs cody's yes).** No old binary may start on a directory that has io_fence.
     - Deleting the marker can't protect the old binary: it runs no barrier.
     - This joins R-23 (rollback is already a blocker). No removal tool is proposed.
5. Unchanged: recovery order, the existing formats, the wire and the write path.

## 5. Breaking it

| Case | Outcome |
|---|---|
| Lock inherited by a forked child | FACT-SRC: src/ and tools/ have no fork, posix_spawn or system. An embedding app that forks keeps the lock while that child lives; the barrier waits, then refuses at 120 s. Conservative, never a false pass. |
| Another fd of the same open file (dup) | Same lock, released together. The barrier opens its own file, so it conflicts as intended. |
| Same-process restart with the old Engine's fds still open | The barrier times out and refuses instead of reading. FACT-SRC: WalStream's destructor closes fd_ and SegmentPreparer's destructor closes spare fds (storage.cpp ~906-915), so a normal stop releases them. Test T4. |
| New segment created just before the kill | Created O_EXCL and flocked before any write, so any file with writes in flight is locked. |
| Rename (spare.tmp to a segment name) | Same inode and open file; the lock moves with it. The barrier lists the directory after the dead process is gone. Renames, unlinks and creates are synchronous syscalls, and the ring only does writev and fsync (runtime.cpp), so the listing can't change under it. |
| Reclaim, or an unlink before the late write | An unlinked inode is neither listed nor read. Harmless (FINDING 4a). |
| Unknown names in wal/s*/ | All regular files are locked; name checks come later (R-38, R-47). Symlinks fail O_NOFOLLOW and are left to those checks. |
| Standby and catch-up readers | The standby's WalStream uses the same open_segment and runs the same barrier at restart. Catch-up and Sender readers open read-only and never flock, so there is no conflict with the live writer. |
| Seed | Seed writes are synchronous write+fsync, not ring writes (FACT-SRC), so no flock is needed. |
| Checkpoint parts | Covered (F-1). The barrier also drains them, so FINDING 4b's counter-argument is no longer load-bearing. |
| Uncommitted part reused at seq = active_ckpt + 1 | Same path. The barrier has drained the dead writer before the new open's O_TRUNC. |
| Old binary died, new binary starts | io_fence is absent and data is present, so the start refuses at 4(d), whatever the elapsed time. Only a kernel reboot since the last unfenced writer qualifies (Rule Q); the operator then attests it with --io-fence-adopt (section 4.4). |
| Old binary run after io_fence exists (downgrade) | Prohibited (4.4). Deleting the marker alone would not protect the old binary's reads. |
| Unfenced A dies with I/O in flight, unfenced B starts and stops cleanly, then C adopts (Codex) | Rule Q: a reboot after B (the last unfenced writer). Rule I: B was an unfenced restart after an unclean stop, so A's node's standbys that caught up across B get a whole-node reseed. T9 case. |
| io_fence written, then a crash before any ring write | Locks are taken from the first write on, so the marker is never ahead of the protection. |
| NFS | nfs_flock emulates flock with POSIX locks (fs/nfs/file.c), dropped at filp_close on exit, so the barrier is absent. No worse than today (INF). |
| overlayfs, FUSE, CIFS | Not examined; overlayfs and network filesystems are already unsupported. |
| Device that never completes the I/O | Refuses after 120 s, naming the file. |

## 6. Cost
- Nothing added per write or flush.
- One flock syscall per segment, spare or part created, on a descriptor already held; no new descriptors.
- At start: one open, flock and close per file under wal/s*/ and ckpt/*/, one at a time, so at most one
  extra descriptor at once.
- Wait = the dead process's slowest in-flight write: about 0 on an idle disk, 15-25 ms here under load.

## 7. Retirement
- Once the supported kernel floor has E2 (7.4+ or a vendor backport), SIGKILLed requests finish before
  the reap and the locks are always free at start.
- Then delete the barrier, the three flock calls and T6, about 20 lines. io_fence and its check stay until
  no supported binary lacks the flocks; after that, (d) only concerns pre-fix directories.
- No runtime kernel-version switch (KISS).

## 8. Tests (regression first, F1)
- **T1, deterministic.** The barrier waits while another open file holds LOCK_EX on a segment, and
  proceeds when it is released.
- **T2.** It refuses, naming the file, when the lock is never released. Needs a test-only bound shorter
  than 120 s.
- **T3, hosted rate test under dd load.**
  - SIGKILL the writer mid-flush in a loop, restart, then restart again; expect no WAL gap.
  - Check payload identity through standby catch-up from L-1 and from L, and after promotion (Codex,
    PR 421).
  - Before the fix: a few percent of trials (FINDING 3).
- **T4.** An in-process stop/start on the same dir passes the barrier without waiting.
- **T5.** Two live engines are still refused by the dir lock.
- **T6, the F-2 guard.** A source tripwire. It fails if either runtime's ring init passes flags other
  than 0:
  - src/native/runtime.cpp:514;
  - src/seastar/runtime.cc:257.

  It also fails if src/ calls io_uring_register_files or io_uring_register_files_update, or sets up
  SQPOLL or ATTACH_WQ. io_uring_register_eventfd and register_iowq_aff are allowed, since they don't
  touch files. The failure message points to this section.
- **T7.** A part being written by another open file blocks the barrier, as T1 does for segments.
- **T8, writer side, deterministic.**
  - After each of the three writer paths, a separate open of the file gets EWOULDBLOCK from
    flock(LOCK_EX|LOCK_NB). The paths are WalStream::open_segment, SegmentPreparer::prepare followed by
    take_spare's rename (checked under the segment name), and the part open.
  - Mutants: removing each flock call, one at a time, must fail T8.
- **T9, upgrade.**
  - Set up a directory with WAL and ckpt data and no io_fence, plus an unprotected writer: a child
    holding the segment open with no flock.
  - Start the engine with a shortened test bound, and again after a delay beyond that bound. Both must
    refuse at (d). Elapsed time never admits.
  - With --io-fence-adopt it proceeds and writes io_fence.
  - The next plain start proceeds.
  - A corrupt io_fence refuses (b).
  - A/B/C: an unfenced writer A holds a segment open, and a clean start/stop on the same dir by an old
    (unfenced) binary or a stand-in for one (B; a new-binary B would itself refuse at (d)) leaves
    A's file open. The new binary C refuses without the flag, however long it waits.
    - The test can't check the operator's attestation. It checks that nothing short of the flag admits.
      The unknown-history decision (reboot, then Rule I) is the upgrade notes' checklist, not code.
- **T10, fail-closed walk.** Each of these refuses, naming the path:
  - a symlink at each level;
  - a FIFO in wal/s000/;
  - an unreadable ckpt/<seq>/;
  - a file in place of wal/s000.

## 9. Scope of the claim (F-5)
- Shown only on ext4, kernel 6.18.44, on this cloud container. Not tested: XFS, btrfs, other kernels,
  the hosted runner kernel.
- R640 data mount, from docs/R640_TOPOLOGY.md (manifest b; not re-checked): ext4 with default options
  at /srv/snc-data on the Samsung SAS SSD, Ubuntu 24.04 kernel 6.8.0-149-generic.
- AFR-R-49 is not called closed on the R640 until T3 has run on that mount and kernel. That needs
  cody's hands (R640 card).
- Building the fix needs cody's separate authorization after Codex and Duet approve this design. Merging
  it needs R640 qualification: T3 on /srv/snc-data.
- Kernel 6.8 has the same exit logic (FINDING 2, read), so the defect is expected there too (INF).

## 10. As built
- Code: `lock_ring_file` and `io_fence_start` (src/core/storage.cpp); the three writer calls; the start
  call right after the data-dir lock (engine.cpp); `Config::io_fence_adopt`, `Config::io_fence_wait_ms`
  (default 120000; tests shorten it); `snc_server --io-fence-adopt`.
- Differences from section 4:
  - (d) and the 120 s refusal throw `std::runtime_error`, like the other start refusals, instead of
    `storage_fatal`: the start fails before any write either way, and snc_server exits nonzero with the
    message. A damaged marker and walk errors stay `storage_fatal`.
  - The refusal message gives the bound in ms.
- Tests: tests/test_io_fence.cpp, T1, T2, T4-T10. Mutants (each alone, all caught): each of the three
  writer locks removed, the barrier's lock loop removed, the ckpt/ walk removed, ckpt/ walked only after
  the (d) decision, the bound reset per file, the (d) check removed, the marker's crc check removed,
  lstat replaced by stat. T10 cannot make ckpt/<seq>/ unreadable: tests run as root, and root reads it anyway.
- T3: hosted and R640 results in docs/r640/AFR_R49_T3.md. On the R640, T3 was inconclusive and the late-write
  probe (T3b) stood in for it, by cody's decision of 2026-12-18.

### Upgrade checklist (Rule Q and Rule I)
1. Stop SNC on the node. Reboot the machine (a container restart is not a reboot).
2. Start the new binary once with `--io-fence-adopt`. It logs the attestation and writes `io_fence`.
   Later starts need no flag.
3. If this directory was ever restarted by an unfenced binary after an unclean stop, or its history is
   unknown: its own recovery is the check (a "WAL gap" refusal or a pass), and every standby that
   caught up from it across such a restart is reseeded whole (OD-13) before it is trusted or promoted.
4. Never start an older binary on a directory that has `io_fence`. Nothing detects it: the marker stays
   valid, the old binary takes no locks, and the next fenced start finds none to wait for.
5. `--io-fence-adopt` is for that one start. Left in a service file, it would adopt again, unchecked, a
   directory that later lost its marker.
6. `wal/`, `ckpt/` and their subdirectories must be real directories. A symlink at any level is refused
   now (it was followed before); use a bind mount instead.

