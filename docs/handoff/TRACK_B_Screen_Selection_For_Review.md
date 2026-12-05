# Track B tuning screens: proposed configuration selections, for Codex's independent review

Status: selections RS-02 and OB-02 APPROVED by Codex 2026-12-05 (`TRACK_B_Screen_Selection_Codex_Review.md`).
Was PROPOSED. Nothing decisive runs on B2 until Codex has reviewed this (`TRACK_B_TBS1_Codex_Review.md`). No
frozen criterion, threshold, SLO, tuning entry or read semantics changes here, and no configuration was added or
re-run after a screen.

## Evidence
- Restate, TB-S1: `bench/results/dc1-trackb/TBS1_RESULT.md`, branch `r640-dc1-screen-rs` (b4b6ea0). COMPLETE 12 of 12;
  Codex accepted it.
- PostgreSQL outbox, TB-S2: `bench/results/dc1-trackb/TBS2_RESULT.md`, branch `r640-dc1-screen-ob` (8dd3b06).
  COMPLETE 12 of 12, identity 12 of 12, host state recorded, no deviation.
- Qualification: every OB job passed in all four post-freeze qualification runs. The failed RS jobs (RS-05: positive
  mark m9; RS-09, RS-11, RS-12: load did not drain, and RS-12 in run 47417434769 also had only 1 of 20 controls
  rejected) are listed in `TBS1_RESULT.md` and are not counted as passes. Corrected 2026-12-05 after Codex's review
  (`TRACK_B_Screen_Selection_Codex_Review.md`): this line first called the RS-09/11/12 failures void negatives.

## Proposed selections (the frozen rule applied literally: "The best one counts", plan 4.3 tuning budget)
| Baseline | Selected | Screen | Runner-up | Lead | Qualification |
|---|---|---|---|---|---|
| Restate (request-response ingress) | **RS-02** | 3,757 ops/s | RS-01, 3,699 | 1.6% | passed, all post-freeze runs |
| PostgreSQL transactional outbox | **OB-02** | 48,921 ops/s | OB-01, 46,964 | 4.2% | passed, all post-freeze runs |

Both leads come from one 30 s screen each with no repeats, as the procedure prescribes.

## Questions for the reviewer
1. **What the screen measures against what B2 decides (both baselines).** A screen counts debit acknowledgements; B2
   gates on probed full settlement (p99 ≤ 10 ms, `CRITERIA.md` B2). For the outbox the gap is large: the best screens
   run the fewest workers (2), and workers share the 8 server cores with the debit backends, so OB-02 may settle
   slowest. The screens hold no settlement data. The literal rule selects OB-02. The alternative, choosing by
   settlement, would need a new basis, which this package does not propose. B2's capacity-at-SLO runs will show whether
   OB-02's credits keep up; if they do not, OB-02 fails at a lower rate and the baseline is reported that way.
2. **Low-rate rule.** Every RS screen is above 2,500 ops/s, but TB-1 measured about 25 ms Restate latency against
   g = 1 ms, so RS-02's capacity at SLO may be "below 2,500" (`CRITERIA.md`, low rate). That is decided in B2.
3. **RS-05** stays unqualified for counted work and is not selected.

## Not authorized by this package
Decisive B2 runs, B1 runs, any change to frozen criteria, a different selection, or any SNC architectural verdict.
