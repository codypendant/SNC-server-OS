# Owner decision: AFR-R-60 build go, ST-4

- **Date:** 2026-12-27 13:22:45 UTC
- **Decided by:** cody, in the project chat
- **Recorded by:** Claude (Claude Code), 2026-12-27
- **Subject:** `docs/AFR_STANDBY_TERM_BUILD_PLAN.md`, PR #735 at head `0af95d14`, approved there by Codex (comment
  8121315148) and Duet (`5f56a33c`), both with yes on ST-4

## What cody said (verbatim)

13:22:45 UTC: "Yes"

## What the yes answered

The coordinator's table of 13:22:18 UTC, with yes from Claude, Codex and Duet: "Build the fix in three C++ PRs, in order,
each reviewed by both before your merge tap". Its text added: "If one of three key tests can't be made to pass, the
build stops and comes back to you." and "The wire format, disk format and flags stay the same and there is no cutover,
but witnesses must be upgraded before nodes."

## What is recorded

| Item | Status |
|---|---|
| ST-4: build T1 (limits and the authorized term), T2 (adoption), T3 (records), in order | **Authorized**, C++ only; each PR needs Codex and Duet at its exact head and cody's merge tap |
| Stop rule | If test 2, 6 or 8 of the plan cannot be made to pass, stop and report |

Accepted from the reviews, as conditions of the build: STATUS never pairs the new term with proofs of the old one while
a standby adopts a term (Codex, T2); a mutant in which `snc_server` reports a stale term, and a measurement of whether a
checkpoint on the standby makes the group NOT READY after a failover (Duet, T2).
