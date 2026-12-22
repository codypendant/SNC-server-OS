# Duet review: PR #558 (docs follow-up to #555) at 2613a6ff

- Head: `2613a6ff3cb23cc1162cdfc1f6f13dc32b54626c`, base main `7658f364`. Rechecked before writing: unchanged, open.
- Codex verdict on this head: none yet (no PR comments or reviews when checked).

## Verdict: FINDINGS (one line), the other two lines APPROVE

### F-1: "Contract status is unchanged by those merges" contradicts the register's own condition

- The new line in `docs/AFR_AUTHORITY_REFOUND.md` came from our own N-1 on #555. That N-1 was wrong, and this
  is our correction.
- `docs/SNC_GUARANTEES.md` (witness-restore row, line 86 at this head) says a declared restore of the `leases`
  machine's state "becomes supported for ObjectID uniqueness once that build merges with its tests, within the
  stated limit R1". AFR-R-19 (line 292) says "until it merges with its tests, restore stays out of contract (F-0)".
  (CONFIRMED by reading.)
- The build merged on 2026-12-20 as PRs 488, 490 and 495 (the refound doc's own status line). The tests it names
  exist on main `7658f364`: T1, T2, T6-T10 and T15 in `tests/test_refound_state.py`, plus the `procedure` case;
  the rebind tests T5, T11, T12 and T16 in `tests/test_lease_authority.cpp` (`rebind()`, line 2533).
  (CONFIRMED by reading. We did not run them for this review.)
- The register was last changed on 2026-12-19 (#485), before those merges. So by the register's own words, the
  condition looks met (INFERRED), and the row was not updated. The refound doc's own line 14 says the same:
  "AFR-R-19 stays UNRESOLVED until a design is accepted and built". It is now accepted and built.
- The new line tells a reader that the merges did not change the contract. The register says they did, on its
  own terms. Two readings remain, and choosing between them is for Fable and Cody, not this PR:
  1. The condition is met. Update the register row and AFR-R-19 to say that a declared restore is supported
     within R1 (R2 and R3 stay out of contract), and drop or reword the new line.
  2. Something is still missing (for example a test not yet run in CI, or an owner sign-off). Then the new line
     should name it: "The register row still reads as before the merges; support takes effect when X."
- Suggested minimal fix for this PR, if the decision is deferred: replace the line with "The witness-restore row in
  `docs/SNC_GUARANTEES.md` (RF-1) has not been updated since these merges; whether they meet its condition is
  not yet recorded."

### Lines that hold (CONFIRMED)

- README: "Status (11 December 2026)" becomes "Status". No in-repo link uses the old anchor (grep for
  `#status` and `status-11` found none).
- `docs/PORT_AUTHENTICATION_DESIGN.md`: S3 merged as #357, `3b83346`, 2026-12-17. That matches git:
  `3b833460`, 2026-12-17 14:12 -0600, PR (#357).

## Limits

- The refound and rebind tests were not run here. The claim that they exist comes from reading the code.
- Whether RF-1's condition counts as met is an owner or lead decision, so it is labeled INFERRED.
