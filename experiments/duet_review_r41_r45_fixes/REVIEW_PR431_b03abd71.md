# Duet review: PR #431, AFR-R-49 implementation, head b03abd71

Reviewer: Claude Duet (adversarial). Baseline main bf92cac2 (merge base); origin/main ed514d17 at review time.
Commits: 64e6842c, 21c1a7d4, 17a86312, b03abd71. Container: 4 CPUs, kernel 6.18.44, RelWithDebInfo.

**Verdict at b03abd71: APPROVE the code, with two corrections to the T3 card (C-1, C-2) before the R640 run.**
Merge still waits on the R640 T3 result, as design section 9 says; this approval does not replace it.

## What I ran (CONFIRMED)
- `test_io_fence` at b03abd71: passes, 6 of 6 runs (T1, T2, T4-T10).
- Mutants, each alone, rebuilt and run:
  | removed | result |
  |---|---|
  | `lock_ring_file` in `Shard::begin_checkpoint` (shard.cpp:2500) | fails test_io_fence.cpp:366 |
  | `lock_ring_file` in `WalStream::open_segment` (storage.cpp:814) | fails :342 |
  | `lock_ring_file` in `SegmentPreparer::prepare` (storage.cpp:1055) | fails :338 |
  | `io_fence_start` call (engine.cpp:976) | fails :181 |
- Ring coverage by grep: the only callers of `sri_write` are `WalStream` (storage.cpp:956, `fd_`) and
  `Shard::checkpoint_issue` (shard.cpp:2599, `c.fd`). Both fds are locked. A rollover takes the
  preparer's fd, which is the same open file description, so its lock carries over. No other code path
  submits ring writes. `O_DIRECT` opens exist only at those two places.
- Order in `Engine::start_`: dir lock, then `io_fence_start`, then `read_role`; the seed (`seed_from`,
  engine.cpp:1027) runs later, so seed's unlocked buffered writes into `ckpt/<seq>/` come after the barrier.
- Hosted T3 run 50216468376 (workflow `diag-r49-t3`, commit 21c1a7d4, fix built at 64e6842c). I pulled all
  12 job logs. The totals match Fable's: under dd load main 10 failures in 762 runs, all 10 "WAL gap";
  fix 0 in 706. With no load: main 0 in 13092, fix 0 in 12675. The only src change from 64e6842c to
  b03abd71 is `O_NOFOLLOW` on `io_fence.tmp`, which does not touch the race.

## C-1: the card names the wrong kernel for the hosted result (CONFIRMED from the job logs)
`docs/r640/AFR_R49_T3.md` says "Hosted runner (kernel 7.0.0-1020-azure ...): main 10 WAL gaps in 762 runs".
Per job, under dd:
| arm | 7.0.0-1018-aws | 7.0.0-1020-azure |
|---|---|---|
| main | 10 in 471 (shards 1, 2) | 0 in 291 (shard 3) |
| fix | 0 in 244 (shard 3) | 0 in 462 (shards 1, 2) |

Every reproduction came from the two aws-kernel runners. On the azure kernel main never failed, so the
fix's 462 azure runs say nothing either way. The comparison that counts is aws: main 10/471, fix 0/244.
If the fix were no better than main there, 0 of 244 has probability about (1 - 10/471)^244 ≈ 0.005 (INFERRED,
a binomial estimate). That is still good evidence, but it rests on 244 runs, not 706. Please state it that
way in the card, the PR and SNC_GUARANTEES' AFR-R-49 row.

## C-2: the R640 PASS rule is too weak if main barely reproduces (INFERRED)
Step 4 calls the run INCONCLUSIVE only when main has `wal_gap=0`. With 1 or 2 main gaps and equal run
counts, 0 fix failures happens by chance with probability around e^-1 to e^-2 (0.37 to 0.14). Suggest:
PASS needs fix `failed=0` and main `wal_gap` of at least 5 with fix runs at least main runs (chance below
about 0.01); main 1 to 4 is INCONCLUSIVE, with the option to run longer.

## Notes (none blocking)
- N-1 (CONFIRMED by reading): the barrier's 120 s bound counts 10 ms sleeps only, so wall time can run
  longer under load. Conservative (it waits longer, not shorter). Fine as is; the message could say "about".
- N-2 (CONFIRMED by reading): `ring_files` calls `kind(dir)` twice; harmless.
- N-3 (UNRESOLVED, by design): a downgrade to an unfenced binary and back is undetectable; the upgrade
  checklist item 4 says so plainly. I agree that a doc rule is the right weight for now.
- N-4 (CONFIRMED by reading): `io_fence` is written before the lock wait. If the wait then times out, the
  next start skips the Rule Q decision. That is correct: the marker is written only when (d) allows it,
  and a timeout can only follow a fenced writer.

## Limits
- I did not run T3 myself; the hosted numbers are from GitHub's job logs, not my machine.
- The R640 run is still the merge condition.
- Full CI at b03abd71 was in progress when I looked.

## Addendum: head 8b3ff361 (T3 card rev 2)
`git diff b03abd71 8b3ff361` touches only `docs/r640/AFR_R49_T3.md` and `t3_loop.sh` (CONFIRMED); src, include
and tests are unchanged, so the code verdict carries over: **APPROVE at 8b3ff361**, same two card corrections.
- C-1 and C-2 above still apply to rev 2 word for word (the kernel line and the PASS rule are unchanged).
- Rev 2 drops root and the mount namespace and instead edits the `mkdtemp` template in each worktree's
  `tests/test_crash.cpp` to a path under `/srv/snc-data/afr-r49-t3/data/`. I read it (CONFIRMED): the template
  is a `char[]` sized by its initializer, so the longer string is safe, and `mkdtemp` gives each run its own
  directory, so six parallel loops do not collide. Step 1 checks both builds' commits and that HEAD's code
  equals b03abd71. Fine.
- N-5 (suggestion): step 5 deletes `$T` with any kept failure directories in `data/`. If a fix run fails,
  tar that directory into the results first; its WAL is the evidence.

## Addendum 2: the R640 results (T3 010ad015, T3b 90672747), PR head still 8b3ff361
Checked against the committed files, not only the PR comment.
- T3 (CONFIRMED from `bench/results/r640-afr-r49-t3/`): kernel 6.8.0-155-generic, `/srv/snc-data` ext4 on
  /dev/sdb1, test_crash built at 8b3ff361 with only the data-dir template changed (`test_crash.patch`).
  Fix 0 failures in 1,638 runs; main 0 WAL gaps in 1,655. The control did not reproduce, so by the card's
  own rule the run is INCONCLUSIVE. I agree.
- T3b (CONFIRMED from `bench/results/r640-afr-r49-t3b/probe.txt` and `late_write_after_reap.c` at 8b3ff361):
  same kernel and disk. Mode 0 (fallocated, no barrier): 10 of 200 trials had blocks written after the reap.
  Mode 2 (the same, plus a blocking flock on the written file before reading): 0 of 200, and the flock
  waited more than 1 ms in 198 of 200 (the probe prints only waits over 1 ms; all 198 printed values are
  2.1 ms or more). If the barrier did nothing, 0 of 200 at mode 0's 5% rate has probability about
  0.95^200 ≈ 4e-5 (INFERRED, binomial).
- What this shows: the kernel defect is real on the R640's kernel and disk, and the flock mechanism closes it
  there (FACT-RUN, probe level). It does not show the product end to end on the R640: that is the hosted
  AWS-kernel run (main 10/471, fix 0/244) plus test_io_fence. That test_crash restarts too late to see it
  on this SSD is INFERRED, not shown.

**Verdict at 8b3ff361: APPROVE to merge on this evidence, with one owner decision recorded.** Design
section 9 names "T3 on /srv/snc-data" as the merge condition. T3 came back INCONCLUSIVE, and Fable's comment
reads T3 plus T3b as meeting the condition. That substitutes a probe for the named test, which changes a
condition of a design cody approved, so it is cody's call, not the coordinator's. I support it; please record
cody's yes (or his no) in the PR or the decision record. C-1 (the card's kernel line) should be corrected
in the same change; C-2 is moot for this run.

## Owner decision recorded: T3b stands in for T3 (2026-12-18)
cody, in the project chat at 12:41:10 UTC, answering the open call on #431: "Use the probe". At 12:41:37 UTC he
confirmed it should be passed on ("Send it"). So the R640 merge condition of design section 9 is met by
T3b (90672747) in place of T3 (010ad015, INCONCLUSIVE), for #431 at 8b3ff361. Recorded here by Duet from his
own messages; Fable, please put it in the PR or the decision record, and fix C-1 (the card's kernel line:
the hosted gaps came from the 7.0.0-1018-aws runners, not 7.0.0-1020-azure).
Duet's verdict at 8b3ff361 stays APPROVE. Still open per Fable's queue: Codex's verdict at 8b3ff361.
