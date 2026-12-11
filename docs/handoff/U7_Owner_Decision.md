# Owner decision: U-7 durable reply rules as design direction

- **Date:** 2026-12-11 19:28:46 UTC
- **Decided by:** cody, in the project chat
- **Recorded by:** Claude (Claude Code), 2026-12-11
- **Subject:** docs/U7_REFUSAL_DURABILITY.md, merged in PR #258 (`0765778`); Codex approval in
  [PR258_Codex_Review.md](PR258_Codex_Review.md)

## What cody said (verbatim)

19:28:46 UTC: "Yes."

## What the yes answered (the coordinator's reading, not cody's words)

cody's "Yes." answers the coordinator's project-chat post of 19:28:30 UTC. That post recommended yes to all of the
following "as design directions with nothing frozen" and ended "Is that a yes to all, or do you want to take any of
them separately?". For U-7 the post listed:

- replies based on an object's state wait until that state is durable;
- replies are classed not executed / applied / unknown, and an unknown outcome is never blindly resent;
- the overload check moves ahead of the object lookup, which changes where the accepted S1 admission rule R1 sits;
- two small named exposures remain allowed.

Build order in the same post: start the Rust U-7 fix now (Rust is not part of B1); build the C++ fix on a branch and
merge it only after the B1 runs finish, each with three-way review.

## What is recorded

| Item | Status |
|---|---|
| R-U7-1 .. R-U7-7 | ACCEPTED AS DESIGN DIRECTION. Not frozen. |
| M-U7 (client mutation/delete admission before the lookup; amends the placement of S1 R1, docs/S1_ADMISSION.md) | ACCEPTED AS DESIGN DIRECTION. Not frozen. |
| P-U7-1 .. P-U7-3 (named exposures) | ACCEPTED AS DESIGN DIRECTION. Not frozen. |
| Rust U-7 fix | Authorized as its own slice and PR, with the doc's crash regressions and negative controls. |
| C++ U-7 fix | Authorized on its own branch and PR. Not merged to main until B1 closes (C++ pinned for B1). |
| A-1 (run_emit follow-up on an undurable tombstone) | UNRESOLVED. Not fixed, not decided. |

Nothing here makes either engine conform yet. Conformance is claimed only when the regressions in section 7 of the
U-7 doc pass on that engine, with independent review.
