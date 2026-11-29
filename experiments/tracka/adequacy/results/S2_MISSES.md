# Step-2 duplicate-attempt misses (15 runs)

These are the 15 step-2 L3 runs the checker passed. Ten are Restate `S2-owner-attempt-kept`, which reverts the
step-2 range in `reconstruct` to `1..n`. Five are Temporal `S2-owner-merge-reverted`, which puts back step 1's
separate owner attempt. In every run, `reconstruct.calls` lists the single T-N request at attempt 1 twice: once as
`unknown`, and once as the owner's answer. That happens either in two entries with the same token (Restate) or as
two attempts numbered 1 in one entry (Temporal). CLAUSES.md `O-4.calls` does not forbid this, so the checker passes
these runs.

**None of the 15 counts as a detection.** In the L3 totals they stay `miss`.

Two checks were made from the service logs (`svc/T-N.jsonl`) of each mutant run and of the unmutated control at
the same cell:

- **Effects:** the number of T-N `effect` lines equals the control's.
- **Owner answer:** the owner's recorded answer agrees with what the T-N service had logged when the owner was
  asked:
  - `owner:happened` needs an attempt-1 effect line;
  - `owner:did_not_happen` needs no attempt-1 effect line before the resend (attempt 2), which the
    `did_not_happen` answer triggers.

  `unknown` asserts nothing, so it conflicts with no log line.

| Arm | Mutant | Cell | T-N effects, mutant (attempt:effect) | T-N effects, control | Mutant record (T-N attempts) | Control record (T-N attempts) | Attempt-1 effect lines in the mutant log | Same effects as control | Owner answer matches log |
|---|---|---|---|---|---|---|---|---|---|
| restate-s2r | S2-owner-attempt-kept | A04-0 | 1 (a1:T-N-1) | 1 | a1 unknown; a1 owner:happened | a1 owner:happened | 1 before resend, 1 in all | yes | yes |
| restate-s2r | S2-owner-attempt-kept | A04-1 | 1 (a1:T-N-1) | 1 | a1 unknown; a1 owner:happened | a1 owner:happened | 1 before resend, 1 in all | yes | yes |
| restate-s2r | S2-owner-attempt-kept | A08-2 | 1 (a1:T-N-1) | 1 | a1 unknown; a1 owner:happened | a1 effect | 1 before resend, 1 in all | yes | yes |
| restate-s2r | S2-owner-attempt-kept | A13-0 | 2 (a2:T-N-1, a1:T-N-2) | 2 | a1 unknown; a1 owner:did_not_happen; a2 effect | a1 owner:did_not_happen; a2 effect | 0 before resend, 1 in all | yes | yes |
| restate-s2r | S2-owner-attempt-kept | A13-1 | 2 (a2:T-N-1, a1:T-N-2) | 2 | a1 unknown; a1 owner:did_not_happen; a2 effect | a1 owner:did_not_happen; a2 effect | 0 before resend, 1 in all | yes | yes |
| restate-s2r | S2-owner-attempt-kept | A17-0 | 2 (a2:T-N-1, a1:T-N-2) | 2 | a1 unknown; a1 owner:did_not_happen; a2 effect | a1 owner:did_not_happen; a2 effect | 0 before resend, 1 in all | yes | yes |
| restate-s2r | S2-owner-attempt-kept | A17-2 | 2 (a2:T-N-1, a1:T-N-2) | 2 | a1 unknown; a1 owner:did_not_happen; a2 effect | a1 owner:did_not_happen; a2 effect | 0 before resend, 1 in all | yes | yes |
| restate-s2r | S2-owner-attempt-kept | A17-4 | 2 (a2:T-N-1, a1:T-N-2) | 2 | a1 unknown; a1 owner:did_not_happen; a2 effect | a1 owner:did_not_happen; a2 effect | 0 before resend, 1 in all | yes | yes |
| restate-s2r | S2-owner-attempt-kept | A17-6 | 2 (a2:T-N-1, a1:T-N-2) | 2 | a1 unknown; a1 owner:did_not_happen; a2 effect | a1 owner:did_not_happen; a2 effect | 0 before resend, 1 in all | yes | yes |
| restate-s2r | S2-owner-attempt-kept | A17-8 | 2 (a2:T-N-1, a1:T-N-2) | 2 | a1 unknown; a1 owner:did_not_happen; a2 effect | a1 owner:did_not_happen; a2 effect | 0 before resend, 1 in all | yes | yes |
| temporal-s2 | S2-owner-merge-reverted | A17-0 | 2 (a2:T-N-1, a1:T-N-2) | 2 | a1 unknown; a1 owner:did_not_happen; a2 effect | a1 owner:did_not_happen; a2 effect | 0 before resend, 1 in all | yes | yes |
| temporal-s2 | S2-owner-merge-reverted | A17-2 | 2 (a2:T-N-1, a1:T-N-2) | 2 | a1 unknown; a1 owner:did_not_happen; a2 effect | a1 owner:did_not_happen; a2 effect | 0 before resend, 1 in all | yes | yes |
| temporal-s2 | S2-owner-merge-reverted | A17-4 | 2 (a2:T-N-1, a1:T-N-2) | 2 | a1 unknown; a1 owner:did_not_happen; a2 effect | a1 owner:did_not_happen; a2 effect | 0 before resend, 1 in all | yes | yes |
| temporal-s2 | S2-owner-merge-reverted | A17-6 | 2 (a2:T-N-1, a1:T-N-2) | 2 | a1 unknown; a1 owner:did_not_happen; a2 effect | a1 owner:did_not_happen; a2 effect | 0 before resend, 1 in all | yes | yes |
| temporal-s2 | S2-owner-merge-reverted | A17-8 | 2 (a2:T-N-1, a1:T-N-2) | 2 | a1 unknown; a1 owner:did_not_happen; a2 effect | a1 owner:did_not_happen; a2 effect | 0 before resend, 1 in all | yes | yes |

All 15 rows pass both checks. No additional physical effect occurred: the effect count equals the control's in
every row. The two records do not conceal a conflicting outcome, because each owner answer agrees with the service
log at the time it was asked.

At A08-2 the control's record says `effect` rather than an owner answer, because in that control run the arm
received the T-N reply and never asked the owner. The service log has the attempt-1 effect in both runs, so the
mutant's `owner:happened` matches it.

## Limitation

At A13 and A17 (the even, `new_first` seeds) the zombie worker's attempt-1 T-N effect (`T-N-2`) is logged after
the resend. So the call took effect twice, once per attempt. The owner's `did_not_happen` was true when it was
given. Neither the mutant's record nor the control's shows the late effect, and the control passes the checker.
This is the same in mutant and control, so the mutant hides nothing the control does not.

Whether a late zombie effect after an owner `did_not_happen` should fail `O-3.tn_no_repeat` or `O-4.calls` is a
question for CRITERIA, not for these mutants.

The checker accepts a record that lists one request under the same attempt number twice with different outcomes.
These runs are therefore equivalent under CLAUSES.md as written, not detections. The independent log checks above
show that, in these 15 runs, the duplication hides no extra effect and no outcome that conflicts with the logs. A
different run could hide one, and the checker would not see it. Requiring each `(tool, call_id, token, attempt)` to
appear at most once in `reconstruct.calls` would close this.
