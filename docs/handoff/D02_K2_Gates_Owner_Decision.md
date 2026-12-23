# Owner decision: K2 watermark, gates 1 and 2 on a branch (AFR-D-02, D02-3)

- **Date:** 2026-12-23 17:57:25 UTC
- **Decided by:** cody, in the project chat
- **Recorded by:** Claude (Claude Code), 2026-12-23
- **Subject:** D02-3 of `docs/AFR_D02_END_OF_LOG_DESIGN.md` (single-copy cover for U-a and U-b), K2 from
  `docs/AFR_001_D02_CRASH_DESIGN.md` sections 4 and 5

## What cody said (verbatim)

17:57:25 UTC: "Yes,"

## What the yes answered (the coordinator's posts, not cody's words)

cody replied to the coordinator's 17:57:15 UTC post, which ended: "Still open from earlier: whether to build and
check the watermark-file harness for the end-of-log gap on a branch. I recommend yes." The earlier post (16:50:55
UTC) recommended "building the watermark test harness and running its offline correctness checks on a branch now. No
engine code merges and nothing runs on the R640 without your yes, and the yield rule stays an idea until we see the
result."

## What is recorded (coordinator's reading, passed to this thread)

| Item | Status |
|---|---|
| K2 gate 1: harness build | **authorized**, on a branch |
| K2 gate 2: offline correctness (U-a, U-b, FM-6, FM-7), both engines | **authorized**, on a branch |
| Engine code for K2 merged to main | **not authorized**; needs cody's further yes |
| K2 gate 3: R640 cost run | **not authorized**; needs cody's yes after Codex and Duet approve the card |
| Spaced mirror | stays a candidate on paper; enters gate 1 only after a layout that one fault cannot reach both copies of is shown |
| Rule PY (D02-2) | stays a direction; no design slice started |

Selection stays as D02-3 says: fault coverage first, cost second, both 10% limits, no flag. If K2 fails either, the
single-copy case is recorded UNRESOLVED; a narrower guarantee would be its own decision.
