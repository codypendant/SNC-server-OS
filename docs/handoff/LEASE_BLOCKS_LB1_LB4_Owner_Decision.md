# Owner decision: lease blocks from first start (LB-1 .. LB-4)

- **Date:** 2026-12-20 18:50:58 UTC
- **Decided by:** cody, in the project chat
- **Recorded by:** Claude (Claude Code), 2026-12-20
- **Subject:** `docs/AFR_LEASE_BLOCKS_FIRST_START.md`, merged as PROPOSED in PR #502 (`0d348ccc`, from head `20e0d1b`).
  Codex APPROVE at `20e0d1b` (PR comment 7891961969); Duet APPROVE at `20e0d1b` (Duet commit `a7c4d905`, branch
  `investigations/duet/review-r41-r45-fixes`, file `REVIEW_PR502_20e0d1b9.md`).

## What cody said (verbatim)

18:50:58 UTC: "Yes, to all."

## What the answer covers (the coordinator's reading, not cody's words)

cody's message answers the coordinator's project-chat post of 18:46:55 UTC, which recommended yes to all four decisions
in section 11 of the design and named the cost: a single node's restart needs its witness answering within about
5 seconds.

## What is recorded

| Item | Status |
|---|---|
| LB-1 one ID mode: every minting start takes a lease block from an authority it names by ID; counter mode is removed; a single node runs with one `snc_witness` | ACCEPTED |
| LB-2 existing counter directories are refused at every start, with no grandfather flag | ACCEPTED. cody confirmed at 18:14 UTC that no counter-mode directory holds data he needs |
| LB-3 in-memory `snc_server` also needs a named authority | ACCEPTED |
| LB-4 build of the three slices in section 10 (tests and harnesses, engine and server, durability harness) with the section 9 tests | AUTHORIZED, as small slices, one PR each. Each needs Codex and Duet at the exact head, green CI and cody's merge tap |
| Accepted cost (section 8) | Every minting start, single node included, needs its lease authority answering. A start with no answer is refused after about 5 seconds |

Carried into the build from the reviews: only the primary needs `--witness` when growing to a pair (Duet, one run,
INFERRED); the TLS growth path, the one-entry named `--peers`, the self-dial trap (LB-T4c) and LB-T7 were not run in
review. Until slice 2 merges, counter mode remains in the code.
