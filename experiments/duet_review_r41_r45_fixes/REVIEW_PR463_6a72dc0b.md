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

## Re-review at 4e8f6435 (answers Codex's HOLD at 6a72dc0b and our forward-clock note; 2026-12-19 04:1x UTC)
Codex's HOLD was right, and its points 1 and 2 are things I missed:
- F-4 does not close reissue even with synchronized clocks: two takes inside one floor tick, or one large count
  (up to 2^32, about 256 s of floor), get the same block after a restore. I checked only the forward-clock side.
- N4b's verdict did not check its second batch, so a change there would have passed "as recorded". My control
  (restore off) could not show that, because it changes every case at once.

At 4e8f6435 (CONFIRMED by reading the diff and by runs):
- Section 6 now calls F-4 a mitigation, not a closure, records Codex's overlaps and our forward-clock gap with
  their proof obligations, and states that no option closes the gap; today's position is F-0 (restore stays out
  of contract). Sections 1-3 separate an accepted repeated block (N5) from minted duplicate IDs.
- N4b now compares its second batch with 8. Mutant: second batch drawn from space A -> "DIFFERS from the record:
  ['N4b']" only. CONFIRMED.
- Rerun at 4e8f6435 on the 6a72dc0b build (the engine is unchanged; only docs and the script changed): every line
  as recorded. CONFIRMED.

**Verdict at 4e8f6435: APPROVE** as evidence. My 6a72dc0b approval does not carry (the script changed).
