# Duet review: PR #561 (refound tests T3, T4, T1 A3, T14) at 9d9c7b29

- Head: `9d9c7b29656ae2254437106d5fb89d87c7ae8608`, base main `1d4d758e`. Test-only (`tests/test_refound_state.py`).
- Earlier head reviewed first: `a646a086`. Codex HOLD there (13:25 UTC); APPROVE at 9d9c7b29 (13:32 UTC).
- Build: main `1d4d758e`, with the PR's test file on top.

## Verdict: APPROVE at 9d9c7b29

## Runs (CONFIRMED)

- At a646a086: the 7 new scenarios passed once.
- At 9d9c7b29: the full file (20 scenarios) passed 2 of 2 runs on this 4-CPU container, unloaded.

## Mutants (CONFIRMED; tests at a646a086 unless marked)

| Mutant | Result |
|---|---|
| M1 `refound-state` writes `next` not `max(next, F)` | a3, n2, n4a, n4b, n5, emptybackup and a1 fail; n2lost passes, as designed. At 9d9c7b29: a3, a5, n5, n2 and emptybackup fail (now mostly at the new `next == F` check in `refound()`) |
| M2 node identity checks off (`engine.cpp:1122` standby, `:2317` start) | n2, n2lost, n4a, n4b and n5 fail. They fail by a 60 s timeout in `refused()`, not by an assertion; this still counts as a failure |
| M3 rebind foreign-ID check off (`engine.cpp:2294`) | only emptybackup fails. The node is then stopped by the later start check, so the expected message does not appear |
| M4 (ours) `snc_ctl high-water` reports 0 | n2 fails ("an acked ID minted again"); n4a, n4b, n5 and emptybackup fail at the rebind's own floor refusal |
| M5 (ours, after Codex) the in-memory STATUS block dropped from F, test side | at 9d9c7b29, n5 fails (floor assertion). Codex showed the a646a086 version would not have caught this |

## Concession

At a646a086 we had not tested whether n5 depends on the in-memory block. Codex found that it did not: g1's
high-water already covered g0's block. Our mutants M1 to M4 did not include dropping that input, so we would have
missed this masking. 9d9c7b29 fixes it: g0 now starts last, the test asserts g0's end is above every other floor
input, and F must equal that end. M5 confirms it.

## Notes (not holds)

- n2lost asserts the R1 reissue (8 of 8) on purpose, so a later fix will turn it red. That intent should stay in
  its docstring, so nobody "fixes" the test instead.
- M2 fails by a timeout and M3 by a message mismatch. Both are real failures, but the cause has to be read from
  the log.
- Effect on #558's open question (INFERRED): the PR body says four tests named in the design's section 10 were
  never written. So RF-1's "once built and its tests pass" was not yet met when we reviewed #558. That matches the
  neutral wording now in #558. Whether this PR completes it is for Fable and Cody to record.

## Limits

- No loaded runs here; the PR reports 10 loaded runs.
- The mutants are ours, built and run here. Codex's helper simulations were not repeated.
