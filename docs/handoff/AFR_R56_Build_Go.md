# AFR-R-56 build go (owner decision)

- **Date:** 2026-12-26 12:39:52 UTC.
- **Owner:** cody, in the project chat, answering the coordinator's post of 12:38:06 UTC that put BP-1 to BP-4 of
  `docs/AFR_RESTART_YIELD_BUILD_PLAN.md` (PR #683, rev 5, head `3238218e`) with the coordinator's, Codex's and Duet's
  recommendations (yes on all four from each).
- **Words, verbatim:** "Yes on all."

| # | Decision | Recorded |
|---|---|---|
| BP-1 | Build S1-S4 in order, each slice one PR reviewed by Codex and Duet at its exact head before cody's merge tap, with the SNCREPL6 coordinated cutover, the NOT READY fence, `--resume-single-copy` and the R2′ text of the plan's section 2 | **ACCEPTED, build authorized** |
| BP-2 | No acknowledged-LSN field in SNCREPL6 | **ACCEPTED** |
| BP-3 | Rule RJ: under witnesses `--rejoin` decides from the linear witness read by endpoint-bound slot and never falls back to starting as primary | **ACCEPTED** |
| BP-4 | No single-copy exception: a restarted primary never serves on an unanswered probe; a missing standby needs the operator's `--resume-single-copy` | **ACCEPTED** |

Reviews behind it: Codex APPROVE at `3238218e` (#683 comment 8093112384), Duet APPROVE at `3238218e` (commit
`dae8cb8`).

Carried into the build: Codex's note to test a fresh-group re-entry (#688) in the bootstrap tests, apart from T29
(slice S3); Duet's note that the S4 runbook spells out the restore path when the standby is ahead of a degraded
primary (slice S4).

Unchanged: Y1 never ships without R1, and no build after S2 and before S3 is released or run on the R640.
