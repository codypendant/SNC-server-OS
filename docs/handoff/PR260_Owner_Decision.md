# AFR-R-34 owner decision, 2026-12-11

**cody, 19:28:46 UTC (verbatim):** "Yes."

The context is the coordinator's reading, not cody's words. "Yes." answered the coordinator's project-chat post of
19:28:30 UTC. That post recommended yes to all of the items below "as design directions with nothing frozen", and
ended "Is that a yes to all, or do you want to take any of them separately?". For AFR-R-34 the post listed:
- **M1:** a refused create returns no ID. A create answer carries the ObjectID only with status OK.
- **L1:** replicated groups get their ID blocks only from the witness quorum. Every start as primary and every
  promotion takes a fresh block, or does not happen. A node that can't reach the quorum refuses to start as primary
  or to be promoted, and a replicated configuration with no authority is refused.
- **Build order:** C++ fixes are built on branches and merged only after the B1 runs finish, each with three-way
  review.

## Recorded status

| Item | Status |
|---|---|
| M1 | ACCEPTED AS DESIGN DIRECTION, not frozen |
| L1 (`docs/AFR_LEASE_REUSE.md` section 7.4) | ACCEPTED AS DESIGN DIRECTION, not frozen |
| AFR-G-01 | unweakened, and not yet verified |
| B3d | open until the test that reproduced it passes on real code (I-1) |

## Implementation obligations (Codex, 19:28 UTC)

- I-1 to I-5 (`docs/AFR_LEASE_REUSE.md` section 7.4), covering real witness operation, rollback, deletion,
  checkpoint reclamation and configuration transitions.
- Validate legacy lease ranges before enabling authority-based allocation.
- Forbid falling back to unauthoritative minting once a directory has used authoritative blocks.
- The emulation in PR #260 is not evidence that production C++ satisfies the rule.

## Not decided

- Freezing either rule into the spec.
- Merging any C++ change: the engine stays pinned until B1 closes.
