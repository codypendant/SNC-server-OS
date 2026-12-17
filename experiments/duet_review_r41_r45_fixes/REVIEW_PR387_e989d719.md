# Duet review: PR #387 at e989d719

Head checked with `git ls-remote origin refs/pull/387/head`: e989d7199c15d6686319169a6bbf79afb6415e20.
Base: main 8949c801. One commit, +135/-16.

## Verdict: APPROVE at e989d719, with one test requested (D1, not blocking)

## What was run (CONFIRMED)
- test_replication, plain: passed twice. `stalled reader: 4 readers live after 3 reconnects (16 started)`.
- test_replication through tests/tls_variant.sh (mutual TLS): passed twice, same line.
- Mutant M1, the wait for the shard's previous reader removed (`if (false && prev)`):
  test_replication fails, `16 readers live`, child exit 23. The new test catches it.
- Mutant M2, the 1 MiB cancel check in read_file removed (`if (false && stop && stop())`):
  test_replication passes. Nothing catches it.

## Findings
- D1 (CONFIRMED by M2): the second half of the fix, cancel inside segment reads, has no test.
  The stall hook ignores cancel, so test_stalled_reader can't see whether a cancelled read
  stops within 1 MiB. Suggest a test where a cancelled reader in a large segment returns
  with readers_live back to 0 and no more than about 1 MiB read after the cancel.
- N1 (INFERRED from the code, not measured): readers_live now counts only readers past the
  wait. A reader waiting for the previous one is a live thread the gauge doesn't count.
  Reading the code, each shard has at most one reading, one current waiter, and cancelled
  waiters that exit once stop_disk notifies the old reader's cv, so threads stay bounded.
  A gauge for waiting readers would let a test show that.
- N2 (INFERRED): stopping_ is never cleared once its reader is done. It keeps one DiskRead
  with its frames cleared, so the cost is small.

## Lost-wakeup check (INFERRED from the code)
- reading is set under d->mu after the cancel check; stop_disk reads it under the same lock,
  so either the reader sees cancel or stop_disk records it as stopping_.
- A reader waiting on prev is woken because stop_disk notifies stopping_->cv under its mutex
  after setting cancel; the wait predicate checks cancelled().
- Queue bytes: stop_disk subtracts and zeroes bytes; push refuses after cancel; the
  destructor subtracts 0. No double count found.

## Limits
- Run on one 4-CPU container, not GitHub's runner. Two runs of each variant.
- The full ctest suite was not run, only test_replication.

## Addendum, 15:40 UTC Dec 17: Codex's note
Codex notes that read_file resizes the buffer to the whole segment before the first cancel check.
CONFIRMED by reading storage.cpp at e989d719: `out.resize(st.st_size)` runs before the loop, so a
cancelled reader still allocates up to one segment (64 MiB) once, though it reads at most 1 MiB more.
I agree it isn't blocking. Verdict unchanged: APPROVE at e989d719.
