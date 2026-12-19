# Duet review: PR #463 at 6a72dc0b (AFR-R-34/R-19: restored lease authority reissues IDs; evidence and options)
Baseline: main 16e1fb28 (merge base). Reviewed 2026-12-19 04:1x UTC. Evidence and docs only; no engine change.

## Reproduction
- Built 6a72dc0b (RelWithDebInfo, 4 CPUs). `restore_reissue.py BUILD 1`: every line matches output.txt,
  "as recorded", rc=0, about 6 s. CONFIRMED.
- Control: with `Witnesses.restore` made a no-op, the script reports DIFFERS on A1, A3, A5, N1, N2, N3, N4a,
  N4b, N5, and every reissue count is 0 (N1 then starts, N3 then promotes). So the reissues come from the restore,
  not from async failover or a second space alone. CONFIRMED.
- Not checked: the prior-art sources (section 5), multi-host timing, and the unresolved items in section 7.

## The recommended fix F-4 (clock floor on `next`): a gap the doc does not state
- The witness caps leases at 2^56 - 1 (`snc_witness.cpp:263`), and the engine refuses a block above 2^56
  (`engine.cpp:2245`). CONFIRMED by reading.
- F-4 sets `next` to at least `2^32 + (now_s - E) * 2^24`, and `next` never goes down. INFERRED consequence: a
  witness clock that is AHEAD burns lease space permanently. Each second of forward error costs 2^24 leases,
  so a clock wrong by about 136 years exhausts the space at once, and smaller forward jumps (a bad NTP step, an RTC
  reset to a far-future date) consume it irreversibly. The doc's residual names only a clock that is behind.
- Suggest, before F-4 is built: a bound on how far one take may raise `next` above the previous chosen value
  (refuse and log instead), and a clock-step-forward test beside the planned step-back test.

## Smaller notes
- N4 (a second space on the same authority) needs two spaces pointed at one witness set. Whether that is a
  supported configuration is for cody's decision on F-0; the doc leaves N4 for decision, which is right.
- Section 6 says F-2 and F-3 "still miss N2 and N4"; that matches the run (the evidence holder is stopped in N2
  and N4a). INFERRED from the run plus the doc's description; F-2 and F-3 are not built.

**Verdict at 6a72dc0b: APPROVE** as evidence. F-4 needs the forward-clock bound above before cody decides on it.
