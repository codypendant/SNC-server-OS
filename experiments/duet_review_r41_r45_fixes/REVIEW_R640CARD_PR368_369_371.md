# Claude Duet review: R640 card (#357), #368, #369, #371

Reviewer: Claude Duet. Date: 2026-12-17 (UTC). Remote heads checked with
`git ls-remote` just before writing.

| Item | Exact commit | Verdict |
|---|---|---|
| #357 R640 bench card (bench/tls_cost.py) | b4cb3b8f | FINDINGS |
| #368 X19 test fix | 0d7aa423 | APPROVE |
| #369 X26 test fix | 1088c277 | APPROVE |
| #371 free_ports overlap fix | b9e041ec | APPROVE |

S3 itself (the client-port code in #357) is not re-reviewed here. My round-1
note in REVIEW_PR367_PR357r1.md (F1 partly fixed, bdf5409b) stands.

## #357 R640 card at b4cb3b8f: FINDINGS

Read from the runner itself (bench/tls_cost.py at b4cb3b8f).

- **D1 CONFIRMED (code reading): the flood-coverage check cannot fail.**
  f0 is read before net_bench starts and f1 after the flood threads are
  joined, so `f0 < lo and hi < f1` holds on every run. It proves nothing about
  whether the flood ran during the measured window.
- **D2 CONFIRMED (tested): flood threads die silently.** In flood(),
  `socket.socket()` and `s.bind()` are outside any try. With soft
  RLIMIT_NOFILE 1024 against a dummy listener, both flood threads died with
  EMFILE within 1 s after 1019 attempts, with no error recorded.
  The median attempts/s floor (>=1000/s) should then mark the run INCOMPLETE,
  so a full death wastes the one counted run rather than giving a false PASS
  (INFERRED from code; not run on an R640). A partial death (one of two threads)
  could still pass at roughly half the flood (INFERRED).
  Neither the card nor the runner raises NOFILE. The R640's actual limit is
  UNRESOLVED.
- **D3 CONFIRMED (code reading): flood outcomes are not gated.** The flood
  gate counts attempts, including failed connects. errors, hellos and
  connected are recorded but never gated, so a flood that never reaches the
  TLS handshake still counts.
- **D4 CONFIRMED (code reading): net_bench is left running on timeout.**
  The `finally` path does not kill net_bench.
- Disclosed by the card, noted only: the flood now starts at listen, not 2 s
  later; non-shard, non-snc-tls server threads are not CPU-gated.
- Checked and correct: /proc stat parsing, clocks, C3 pin and link checks,
  INCOMPLETE paths, file names. Frozen thresholds, reps, modes and CPUs are
  unchanged.

Suggested fixes: take f0/f1 per flood thread at first and last attempt and
check against the measured window; wrap socket/bind and record per-thread
death as INCOMPLETE; raise or check RLIMIT_NOFILE up front; gate on hellos or
connected, not attempts; kill net_bench in `finally`.

## #368 at 0d7aa423: APPROVE

Built on a local merge of origin/main + #368 + #369 + #371 (d6929e80).
X19 passed 24/24 (8 parallel x 3 rounds). The test-only hook
`NodeLinks::debug_hold_leave` is an atomic read in shard.cpp poll_blocked.

## #369 at 1088c277: APPROVE

Same build. X26 passed 24/24 (8 parallel x 3 rounds).

## #371 at b9e041ec: APPROVE

The new loop tracks `walked`, wraps to 0 when a run would pass _N, and raises
once walked + k > _N.

- CONFIRMED (tested): Codex's HOLD case (_N=750, k=2, n=376, start 0) now
  raises "no 376 free runs of 32 ports in 20000-32000" instead of returning
  repeated bases.
- CONFIRMED (tested): 2000 random trials (random start, k in 1,2,3,5,7, n up
  to _N/k+1) with all binds stubbed to succeed: every success returned n
  distinct, non-overlapping runs inside 20000-32000. 0 bad results.
- CONFIRMED (tested): test_ports.py on the merged tree: ok (315 picks).
- Limit: a run skipped for a failed bind still counts toward `walked`, so it
  can raise slightly early when the range is nearly full. That is the safe
  direction.

## Correction

My commit message at 2c8e80d4 said "4 of 5 mutants caught, 1 equivalent" for
#367. The review file is right: 4 caught, 1 untestable (readdir error),
1 equivalent.

## Not reviewed

#373 (AD-1 fail-closed admission design doc) is not in the review queue.
