# B2 result: SNC Profile A on the R640

Card `docs/r640/TB_B2.md` (rev 4 for session 1, rev 5 for session 2; authorized by cody 2026-12-05 22:10 UTC).
Session 1 2026-12-05 23:14 to 23:53 UTC at 25967f1; session 2 2026-12-06 01:14 to 01:21 UTC at 5d760be. Evidence:
branch `r640-dc1-b2-snc` (e01ae18, 0d4c9e90), `bench/results/dc1-trackb/b2-r640-snc/`.

## Result: capacity 39,132 ops/s; recovery NOT JUDGED (harness defect)
`status.txt` (runner's words):
```
DONE capacity 39132 ops/s: three confirmation runs passed; recovery at 31305 ops/s: fail (invalid twice) settled
```
- Capacity (FACT): bisection 2,500 to 40,000 passed, 80,000, 56,569, 51,874 and 49,674 failed on overload rejections
  (`errors` 13,155 to 23), 47,568 passed. Confirmation stepped down 5% four times (47,568, 45,302, 43,144, 41,089 each
  failed on 8 to 94 overload rejections) and passed three of three at **39,132 ops/s** (misses 53, 23 and 62 of 9,416;
  allowed 94; 0 errors; conservation ok).
- Recovery (FACT): both runs at 31,305 ops/s killed `snc_server` at 130.0 and 130.1 s of load (window 120 to 140 s);
  it served again after 1.99 and 1.72 s and settled after 2.20 and 1.92 s. Both runs are invalid (rc 2): the judge
  could not read the recovered accounts ("judge could not read: RuntimeError: reads stay overloaded").
- The runner records a recovery invalid twice as "fail (invalid twice)" (frozen rule, #233). Here that label comes
  from a harness defect, not from SNC: see below. Codex (2026-12-06): both attempts are HARNESS-INVALID, not a
  measured SNC failure; recovery correctness stays unproven until the corrected judge completes. The two attempts and
  their recorded verdicts stay as they are; any corrective measurement is a separate, explicitly authorized
  replacement measurement with its own evidence (`docs/handoff/TRACK_B_B2_Codex_Results_Review.md`).

- Replacement measurement (2026-12-07, card TB-B2-SR rev 5, after the judge fix #240): served 1.54 s, settled
  1.745 s, judge passed, one valid attempt. See `B2_SNC_RECOVER_RESULT.md`.

## Recovery judge defect (FACT, root cause)
`bench/durability/snc.py` `read_all` reads in chunks of 256 and bounds its loop with `rounds > 1000`, meant as a bound
on resending overloaded reads; it counts every chunk. The judge reads every created account (1,001,024 = 3,911
chunks), so it stops after 1,000 chunks whatever the server answers. Evidence: both recovery server logs show
exactly 256,001 requests (1,000 chunks of 256 plus the one serving probe) and no overload. The CI rehearsals use
3,000 accounts (12 chunks), so they could not reach the bound. The defect is in the harness only, deterministic at
1M accounts, and would fail every SNC recovery on the R640. Restate and outbox read with their own functions.

## Validity checks
- FACT: identity passed both sessions: freeze 833ef22, `changed since freeze` empty, `dirty` false, Profile A.
- FACT: host 72 CPUs `performance`, `numa_balancing 0` in both sessions; idle baselines 0 queued, 0 flush or FUA.
- FACT: SNC blktrace gate passed: 60,102 flush or FUA requests in 10 s (all `jbd2/sda1-8`), 341,331 queued.

## Deviations
- Session 1 step 2 (2026-12-05 23:10 UTC): the pasted root line lost `+%Y%m%dT%H%M`, so `$(date -u)` word-split; the
  session prefix became `/srv/snc-data/dc1-b2-snc-sSat` and the sampler got IDs `Dec 5 11:10:12 PM UTC 2026 SNC`.
  `root_prep.sh` still printed `ROOT STEP OK`. The R640 Claude stopped before step 3. cody killed the stuck sampler
  and reran step 2 with the literal prefix `dc1-b2-snc-s20261205T2315`; steps 3, 4 and 6b were pointed at that
  session explicitly instead of the card's sort-order pick (the `sSat` files sort last). Recorded in
  `/srv/snc-data/dc1-b2-snc.log` on the data disk only (step 6b does not copy it). The root-owned `sSat` files stay,
  untouched. No run was affected: host settings and the blktrace sample come from the correct session. Fixed for
  later sessions by #238 (root_prep names the session itself and rejects malformed prefixes, IDs or a running
  sampler; card rev 5 matches `s2*` only); session 2 ran on rev 5.
