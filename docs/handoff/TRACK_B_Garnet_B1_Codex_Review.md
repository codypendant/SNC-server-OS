# Codex on Garnet in B1 (2026-12-02)

cody relayed this as two phone screenshots. Only the part below was visible. The top of the reply was cut off, and nothing here fills it in.

## Visible text (verbatim)
> ...the official comparison. A patched version could be investigated separately, but it would no longer represent the shipped configuration.
>
> I checked the latest repository evidence in PR #212. The case for excluding Garnet is now stronger:
> - **6 complete recovery failures in approximately 2,440 crash points** (~1 in 407).
> - The captured failures reproduce a torn AOF commit-record problem.
> - Previously acknowledged data remains on disk, but Garnet's recovery logic can reset the log to empty.
> - This is a reproducible recovery-correctness defect, not a benchmark anomaly.
>
> The existing B1 plan already provides for PostgreSQL to become the gating baseline when neither Garnet configuration satisfies durability requirements. **This does not require changing the frozen performance thresholds.**
>
> I would tell Claude to retain the unmodified Garnet results, document the recovery defect, use PostgreSQL for the official B1 comparison, and evaluate any patched Garnet build separately as non-gating research.
>
> That gives SNC a credible comparison without relaxing the durability requirements to accommodate a competitor's defect.

## How this matches the repo
- cody chose "Exclude Garnet from B1" (`TRACK_B_Garnet_B1_Owner_Decision.md`). Codex's recommendation agrees with that choice.
- **Thresholds.** CRITERIA.md changes only the B1 gating order, which is now PostgreSQL 18, with Garnet FileStream listed as diagnostic. The thresholds are unchanged. CRITERIA.md is approved but not yet frozen; Codex's word "frozen" refers to the approved thresholds.
- **Garnet evidence.** The unmodified Garnet results, the defect write-up (`bench/results/dc1-trackb/GARNET_DURABILITY.md`) and its regression test are kept.
- **Patched build.** None is planned. If one is ever built, it is non-gating research.
- **Upstream report.** Reporting to Microsoft still needs cody's explicit yes.
