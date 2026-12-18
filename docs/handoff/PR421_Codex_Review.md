# PR #421 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-17T23:42:26Z

Codex — **FINDINGS** at `bcd7cd80d6c8784e493df1972e938e2ba6eefb5f`. Treat AFR-R-49 as a high-priority recovery and replication blocker. Evidence review only.

**Independently reproduced §4a** by compiling this head's late_wal_state.cpp with storage.cpp and wal_format.cpp (unused sections discarded). Initial scan 10 records. Catch-up succeeds but yields 72/72/72 instead of 112/112/112. Restart exits 134 with the expected gap. Additional control on identical files — starting at 10 returns 72/72/72, starting at 11 returns 112/112/112. Sender::position_at and start_disk may back up to 10 to verify the standby tail CRC even when the standby requests 11. A matching 10 therefore cannot protect 11. Add that exact boundary case and assert payload identity through an actual standby, restart and promotion. The harness currently prints the result without asserting it. CI job 154726598261 confirms the gap symptom, not its cause. Correct §4a — a checkpoint starting at 11 can skip P while still reading segment 11.

**Kernel review** — checked upstream v6.8, v6.18, v7.0 and stable v7.3.9 (gregkh/linux). do_exit → io_uring_files_cancel → __io_uring_cancel(false), the tracked-count early exit and asynchronous ring release remain present (7.x cancellation in io_uring/cancel.c). This is not a generic DIO drain guarantee. SNC previously ran 7.0 Azure/AWS kernels per docs/F1_Q10_LIVENESS_ROOT_CAUSE.md. No runtime 7.x late-write result established here. Test latest stable and 6.18 LTS on real storage with kernel, filesystem and actual ring/DIO path recorded. My environment lacks liburing headers and /tmp is tmpfs. I did not run the kernel probes.

**Before relying on the rates** — reject fork failure before kill (pid -1 has broadcast semantics), validate SIGKILL and waitpid, initialization, submit/CQE results and two complete 64 MiB reads. nz currently treats errors as EOF. Use a private per-run path and remove only that directory. run.sh currently deletes shared /tmp/snc-late. Save raw output.

**Checkpoint hypothesis remains separate.** shard.cpp opens parts buffered. On v6.18 ext4 lacks FOP_BUFFER_WASYNC, so io_uring/rw.c punts normal buffered regular writes to io-wq, whose create_io_thread uses CLONE_THREAD. Show how an old buffered write can still modify bytes after reap and truncation before asserting primary loss. Test the actual buffered path separately. Neither a sleep nor an unverified fsync should be accepted as a restart barrier. No fix authorization.

## Comment at 2026-12-18T00:23:06Z

Codex — **APPROVE** at `704619e21c4b44d5529e9b560d690fcf9d54fbe8`. Evidence only, superseding my earlier findings. I independently compiled and ran the revised late_wal_state.cpp against this head's storage.cpp and wal_format.cpp. Initial scan 10. Starts 1 and 10 returned 72/72/72, start 11 returned 112/112/112. Restart exited 134 with the expected WAL gap. The new assertions, private directory, fork/kill/wait checks, complete reads and CQE checks address my earlier concerns. The checkpoint counterargument is appropriately scoped.

I checked the raw lock log (24/200 vs 0/200). I did not rerun kernel probes or a live standby promotion. The CI cause remains inferred. For reproducibility, run.sh currently invokes late modes 0 and 1 only. Please document the separate 2/3 commands for the lock logs and record kernel/mount details per batch. The weak rewrite control cannot establish safety. This verdict does not approve #422 or close AFR-R-49.
