# Owner decision: AFR-R-04 request order, RO-1 to RO-5

- **Date:** 2026-12-27 05:38:09 UTC
- **Decided by:** cody, in the project chat
- **Recorded by:** Claude (Claude Code), 2026-12-27
- **Subject:** docs/AFR_REQUEST_ORDER_DESIGN.md section 0, PR #711 at head `e84e9ef3`, approved there by Codex
  (comment 8112989507) and Duet (`e1e5d3fc`)

## What cody said (verbatim)

05:38:09 UTC: "Yes."

## What the yes answered

The coordinator's table of RO-1 to RO-5, each with a recommendation of yes from Claude, Codex and Duet. The table's
text said: "A yes to all five is the go to build it. That is two C++ PRs, the full-queue fix and then the ordering fix,
each reviewed by both before your merge tap. Nothing changes in the wire protocol, the disk format, settings or the
Rust engine, and there is no upgrade step."

## What is recorded

| Item | Status |
|---|---|
| RO-1: requests from one caller to one owner shard are executed in the order they were issued; answers may come back in another order (settles AFR-D-04) | ACCEPTED |
| RO-2: the waiting batch is sent before a request that is not batched and before an index lookup's queries | ACCEPTED |
| RO-3: a request refused before it ran has no place in the order; a missing or unknown answer proves nothing | ACCEPTED |
| RO-4: AFR-R-57 is recorded and fixed first, in its own PR | ACCEPTED |
| RO-5: build of the two C++ slices | Authorized; each needs Codex and Duet at its exact head and cody's merge tap |

Both reviewers asked for one more test in slice 2: a write issued by a refusal goes out after the lookup's queries and
succeeds on its own.
