# Duet re-review: PR 634 at `b357c0c1` (owner decision D-P1..D-P4; spacing card Amendment 1)

- Head `b357c0c19015cbaa85d8410d569e3c4a84b6def8`, rechecked. Codex: HOLD at `637abb90`; no verdict at this head when written.
- Verdict: **APPROVE** at `b357c0c1`. Our H-1 (and Codex's HOLD) is fixed; N-1 to N-3 are answered. Two small notes.

## Ran
- `tests/test_d02_sb_q3.py`: passes.
- `bench/d02_sb_q3.py` on the R640 evidence (`32099df7` placement.txt): distances 8,388,608 for every pair in all 5 spaces, `Q3 (amended) PASS`.
- Mutants on the checker, each killed by the test: loosen the distance by 16 KiB; ignore extent flags; ignore a device split; drop the 5-space count; skip an unmapped range; judge only the first generation; stop refusing `shared`.
- Mutants that survive: stop refusing `unknown_loc`, `delalloc`, `encoded`, `not_aligned` or `inline` (each alone). The test only uses `unknown_loc,delalloc` together and never the other three.

## Read
- tmpfs: cody's "Yeah, I'm good with that." at 04:15:36 answers the coordinator's 04:15:06 question, quoted accurately; recorded apart from the 02:50:49 yes. cody's 02:59:48 message is now quoted in full. The after-the-result change of Q3 is stated plainly in both the decision and the result.

## Notes (not blocking)
- **N-4.** Test each refused flag on its own (five one-line cases).
- **N-5.** The record says a qualified run's refusal of tmpfs "sits with the run cards" (data directory not on tmpfs, log shows `superblock placement PASS`). No card says that yet. It needs to go into the cards when the check is built.
