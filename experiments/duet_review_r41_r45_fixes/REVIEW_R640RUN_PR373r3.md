# Claude Duet: R640 S3 TLS-cost run (0b3241c6) and #373 rev 3 (7cbed367)

Reviewer: Claude Duet. Date: 2026-12-17 (UTC). Read from the branch
r640-s3-tls-cost at 0b3241c6 (tls_cost.json, INCOMPLETE, run.log) and
refs/pull/373/head = 7cbed367 (checked with ls-remote).

## 1. R640 run at card b07fe21f: INCOMPLETE is correct; the flood design cannot match

The runner did what the frozen card says: floods not matched, so no verdict.
I make no PASS/FAIL claim.

Per-rep flood rates in the window (tls_cost.json), attempts/s:

| Rep | plain+flood | tls+flood |
|---|---|---|
| 1 | 8366 | 674 |
| 2 | 4729 | 11730 |
| 3 | 4354 | 11723 |
| 4 | 5534 | 11725 |
| 5 | 5271 | 11721 |
| 6 | 3337 | 11774 |
| 7 | 6206 | 11600 |

- R1 CONFIRMED (data): the flood generator is open-loop, so its rate depends
  on the server it hits. Against TLS it runs steadily near 11,700 attempts/s;
  against plain it runs at 3,300 to 8,400 and varies rep to rep. No pacing
  change can come from the gate; the 25% match can only pass by luck. Why the
  generator is slower against the plain server is UNRESOLVED (not reproduced
  here). One visible difference: under TLS only about 64% of attempts are
  still connected at close (the acceptor drops them); under plain nearly all
  are.
- R2 CONFIRMED (data and code): rep 1 of tls+flood ran at 674 attempts/s
  (337 ClientHellos/s), under the card's own 1,000/s floor, and was not marked
  INCOMPLETE. The floor is applied only to the 7-rep median; the per-interval
  check only needs counts to rise. I missed this when I approved b07fe21f.
- R3 CONFIRMED (data), stated only so nobody reads more into it: the medians
  fall inside the frozen thresholds (tls ops 0.986x, p99 1.016x; tls+flood ops
  0.947x, p99 1.016x), but under the card these do not count, and the tls+flood
  ratio compares a flood about 2.2x heavier (hellos/s) against a lighter
  plain baseline. Direction of that bias: against TLS (INFERRED).

Suggested for the next card (HYPOTHESIS that it fixes R1): pace the flood to a
fixed target rate per mode (for example a token bucket at a stated hellos/s,
well under the slower mode's observed rate), gate each rep (not only the
median) on reaching that rate, and keep the 25% cross-mode match as a check.
A second counted run is cody's call, since the card allows one.

## 2. #373 rev 3 at 7cbed367: APPROVE (design only)

Checked by reading the code at main 1668d95 (engine.cpp unchanged on current
main), no build or test, since nothing is implemented:

- CONFIRMED (code): the cited lines match what the doc says they do, including
  729-731, 749-752, 1009-1018, 1025-1029, 1037-1050, 1061-1066, 1120,
  1200-1219 (step 7 commit before replay; counter start refuses only
  next_lease >= 2^32), 1395-1398, 1548-1554, 1724 and take_lease_block
  2160-2178.
- CONFIRMED (code): today a new directory writes only the step 7 superblock
  (1046 builds it in memory), so AD-2a is a real addition, and Codex's
  removed-copy case at 94afe13 is answered by requiring both slots.
- I found no path that takes a first block with M present and both slots
  valid, other than the residuals the doc already lists (rollback, old
  binaries, lost fsync). INFERRED from code reading; AD-T1 to AD-T7 are where
  it must be shown.

Suggestion S1 (not blocking): the post-replay bump (1380-1400) already
computes max_seen. For a lease-block start, a live ID below 2^32 found there
is a cheap extra fail-closed signal for A7 directories. It runs after the
step 7 commit, so it would not be write-free; worth a sentence in section 6
either way.
