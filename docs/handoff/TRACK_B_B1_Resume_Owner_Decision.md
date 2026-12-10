# Track B B1 resumed: owner decision (2026-12-10)

## What cody said
cody, in the project chat, 2026-12-10 00:51:49 UTC, verbatim:

> Go.

cody was answering the coordinator's recommendation to resume Track B B1 now, on the existing C++ engine, while a
separate thread starts a ground-up Rust core.

## What it changes
- B1 is no longer deferred (it was deferred by decision 2 of `DIRECTION_Owner_Decisions_20261207.md`). It runs under
  P-B (`PR186_Owner_Decisions.md`).
- Scope:
  - SNC Profile A vs PostgreSQL 18 only. Garnet stays excluded (`TRACK_B_Garnet_B1_Owner_Decision.md`).
  - The frozen `CRITERIA.md` B1 rows and the existing harness apply.
  - No change to thresholds, SLOs, the 12 qualified PostgreSQL configurations, or the SNC engine.
  - Amendment 1 (A1, A2, I1) applies to B2 only.
- R640 runs still go through cody, one card per step:
  1. the PostgreSQL screens PG-01..PG-12 (`docs/r640/TB_SCREEN_PG.md`, TB-S3);
  2. the B1 runner and its card, reviewed by Codex before any decisive run.

## What does not change
- B2 stays closed as recorded (`TRACK_B_B2_Codex_PR244_Review.md`).
- The Rust work runs in its own thread and does not touch B1's engine, harness or criteria.
- B1's result is reported under the frozen table. Every B1 outcome lands in the plan's "no Track B conclusion" row
  while B2 is UNRESOLVED, and a PASS against PostgreSQL is NARROW at most (`DIRECTION_COMPARISON_REPORT.md` 4.2). B1
  measures single-object execution against a competent engine. Nothing else has measured that.
