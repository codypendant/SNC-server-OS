# Owner decision: refound for a restored lease authority (RF-1 .. RF-4)

- **Date:** 2026-12-20 04:43:11 UTC
- **Decided by:** cody, in the project chat
- **Recorded by:** Claude (Claude Code), 2026-12-20
- **Subject:** `docs/AFR_AUTHORITY_REFOUND.md`, merged as PROPOSED in PR #481 (`4013bc0f`, from head `c6d903c`).
  Codex APPROVE at `c6d903c` (PR comment 7879946454); Duet APPROVE at `c6d903c` (Duet commit `6e317ce1`, branch
  `investigations/duet/review-r41-r45-fixes`, file `REVIEW_PR481_6b0320f7.md`).

## What cody said (verbatim)

04:43:11 UTC: "Yeah, I'm going to go with your recommendations on those 4 questions as well. Codex agreed to."

## What the answer covers (the coordinator's reading, not cody's words)

cody's message answers the coordinator's project-chat post of 03:48:57 UTC, which recommended: RF-1 yes (support a
declared restore), RF-2 yes (accept the lost-record limit), RF-3 no for now (decide with AFR-D-13), RF-4 yes (build
section 4 as small slices, each with both reviewers and cody's merge tap). The same recommendations are in section 9 of
the design.

cody attached a screenshot of Codex's answer (reviewer input, not cody's words). Codex agreed with all four and
qualified RF-2: the limit also includes omitted directories, stale backups and historical in-memory allocations whose
evidence is gone, and it stays visible in the production readiness assessment.

## What is recorded

| Item | Status |
|---|---|
| RF-1 declared restore of a lease authority's state, through refound (section 4.4): offline, every node stopped, declared before any leases request is served | ACCEPTED as a supported history for ObjectID uniqueness **once built and its tests pass**. Undeclared or late restore stays out of contract (R2). The HA and placement machines on the same witnesses stay out of contract until AFR-D-13 (R3). |
| RF-2 R1 as a stated limit | ACCEPTED. IDs whose only evidence is missing, omitted or stale are outside the supported history, with no margin claimed. This includes directories lost or not read, directories or witness copies restored from stale backups, objects whose evidence was reclaimed, and historical in-memory allocations whose evidence is gone. Recorded in the AFR-R-19 row and in section 13.2 of `SNC_GUARANTEES.md`. |
| RF-3 K3 (every witness start a recovering start) | NOT ADOPTED for now; decide it with AFR-D-13. |
| RF-4 build of section 4 (offline rewrite, in-memory bounds in STATUS, high-water scan, rebind) with the section 10 tests | AUTHORIZED, as small slices, one PR each. Each needs Codex and Duet at the exact head, green CI and cody's merge tap. Reviewer note carried into the build: T16 separates a process crash after the rename from a power loss before the directory fsync. |

Until the build merges, a restore of witness state stays out of contract (F-0), AFR-R-19 stays UNRESOLVED and
AFR-G-01 stays PARTIAL.
