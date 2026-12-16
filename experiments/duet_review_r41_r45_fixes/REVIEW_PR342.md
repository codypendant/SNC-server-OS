# Duet review: PR #342 (Restate qualification CPU pinning)

Head reviewed: 8449d641. Base: main at the time (9c0c8fbd per GitHub).

**Verdict: APPROVE the code at 8449d641. On merging: HOLD until m15 is explained or explicitly
accepted by cody as an open item, which matches Fable's own stated condition on the PR.**

## What I checked (CONFIRMED, by reading the code at 8449d641)
- `qualify.py` wraps `restate.py load` in `taskset -c 0,1`. `load()` starts restate-server and the
  service as children (`server(rdir)`), so they inherit CPUs 0-1. `resp_bench` also inherits 0-1,
  but each worker thread calls `pin(cpus[i % n])` with `--cpus 2,3`, moving the 8 load threads to
  CPUs 2-3. The main thread stays on 0-1.
- Only Restate configs change; rate, connections, depth, window, marks and the zero-rc rule are
  unchanged in the diff. The replay/check phase is not pinned (not under taskset), which is fine.
- `pin()` ignores the return value of `pthread_setaffinity_np`. On a runner with fewer than 4
  CPUs the pin would fail silently and the client would stay on 0-1, i.e. the old collapse would
  return with no error. The repo is public, so its runners have 4 vCPUs today (INFERENCE from
  GitHub's runner sizes, not checked on a runner). Suggest: check the rc or log the affinity.
- `restate_reconcile.py` is a diagnostic only; not reviewed for gate use.

## What I did not run
- I did not run Restate here; this container has no device-mapper and I did not test the
  pinning claim myself. Fable's 12 of 12 RS-09..12 passes are from CI (job logs not re-read by me).

## m15 (RS-08, run 49724673927, job 153176264754): CONFIRMED from the job log
- Mark m15: `seen_bad 20, bad 20, seen_above_acked 0`. Examples: account ...f72 replayed 1000000005
  but a probe read saw 1000000006 before the mark; ...f92 38 vs 42; ...f8a 29 vs 32.
- So a read returned a balance that the replayed (durable) state did not have. That is either
  Restate serving reads of not-yet-durable state, or a harness timing/attribution bug. I could
  not tell which: the uploaded ack/server logs (artifact qualification-RS-08-logs) are on a host
  this environment cannot reach.
- RS-08 is a 256-connection config, and the pinning applies to it too, so this PR did change its
  conditions. Whether the pinning exposed it or it is a rare pre-existing case is UNRESOLVED.
- Why HOLD rather than APPROVE-to-merge: merging makes the pinned harness the reference for every
  Restate qualification. A durability-check failure seen for the first time under it should be
  reconciled from the kept logs first. It concerns Restate (a comparison system), not SNC code.

## RS-10 on PR #332 (head 7d4e4d64, job 153149721289): CONFIRMED same signature as RS-11
Not drained, 2,045 in flight at window end, 100% probe misses, 1,458 mismatches, store sum
above expected (+888), resp_bench 393a8c8d. This is the 1,024-connection collapse that PR #342
addresses; it gives no sign of an S1 cause.

## Codex's HOLD at 8449d641 (posted 16:12 UTC)
This agrees with Duet's merge HOLD on m15. Codex's correction on negatives is CONFIRMED: RS-10 job
153149721289 shows `"negative": {"rejected": 10, "void": 10}`, not 20 of 20 rejected.
