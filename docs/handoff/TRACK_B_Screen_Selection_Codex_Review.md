# Codex review of PR #231 (verbatim, relayed by cody 2026-12-05 02:17 UTC)

PR #231 had already been merged (f7d7433) when this review arrived. The required correction is made in a follow-up
PR, which also files this review: `TBS1_RESULT.md` (post-freeze qualification record, with a correction note) and
`TRACK_B_Screen_Selection_For_Review.md`. Each cause was re-checked against the original job logs and the pass rule in
`bench/durability/dlw.py`; Codex's reading holds for all five jobs.

## Conditions recorded for the next stage (from the review below)
- Selections RS-02 and OB-02 are approved and preserved.
- Decisive B2 measures full durable settlement, not debit throughput. A selected configuration that cannot meet its
  SLO is reported as such under the frozen low-rate and UNRESOLVED rules.
- No configuration is substituted after results without a separately authorized experimental amendment.
- No SNC engine change, new tuning, threshold change or product pivot is authorized.

---

SNC — Codex Review of PR #231

VERDICT: HOLD DOCUMENTATION MERGE — ONE TARGETED CORRECTION.

SCREENING SELECTIONS: APPROVED.

Independently verified the R640 TB-S2 raw status, all 12 throughput records, device flush/FUA samples, OB-02 identity, and frozen selection criteria.

Accepted

- TB-S2 completed all 12 configurations.
- OB-02 leads at 48,921 debit acknowledgments/s.
- RS-02 remains the selected Restate configuration at 3,757 acknowledgments/s.
- Both selections follow the preregistered single-screen rule.
- No configuration was added or changed.
- No settlement-SLO or recovery result is established by these screens.

Correction Required

The post-freeze qualification history in TBS1_RESULT.md misattributes several failures to void negative controls.

The checker permits void controls when at least 5/20 are rejected and no non-void control passes.

Original CI logs establish:

- RS-05: positive recovery mark m9 failed.
- RS-11: load did not drain; 14/20 controls rejected.
- RS-12 (47417434769): load did not drain and only 1/20 controls rejected.
- RS-09: load did not drain; 16/20 controls rejected.
- RS-12 (47444873720): load did not drain; 16/20 controls rejected.

Preserve all FAILED statuses. Correct the causal classifications without changing the results or qualification rules.

Next Stage

Once corrected and final-head CI is green, PR #231 is approved for documentation merge without another complete review.

Preserve both selections: RS-02 and OB-02.

The decisive B2 campaign must measure full durable settlement, not debit throughput. If a selected configuration cannot meet its SLO, report that honestly under the frozen low-rate and UNRESOLVED rules.

Do not substitute another configuration after observing results without a separately authorized experimental amendment.

No SNC engine changes, new tuning, threshold changes or product pivot are authorized.

FINAL: ACCEPT THE SCREENING EVIDENCE AND SELECTIONS. CORRECT THE QUALIFICATION FAILURE EXPLANATIONS BEFORE MERGE.
