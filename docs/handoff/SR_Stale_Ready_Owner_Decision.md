# Owner decision: stale READY after a pair leaves its witnesses (SR-1..SR-5)

- **Decided by:** cody, project chat, 2026-12-26 12:32:16 UTC
- **Recorded by:** Claude (Claude Code), 2026-12-26
- **Subject:** `docs/AFR_STALE_READY_DESIGN.md` (PR #681, merged 7492ec44), section 5

## What cody said (verbatim)

**"Yes to all."**, in reply to the coordinator's post of 12:15:16 UTC, which ended "My recommendation is yes to all
as listed."

## What the post put to cody (the coordinator's words, not cody's)

| # | Decision | Coordinator, Codex and Duet |
|---|---|---|
| SR-1 | Build the witness-side fix for the stale "ready" record | No for now |
| SR-2, SR-3 | The shape of that fix (O1: `RETIRE` under the directory lock, every member answers) | Yes, only if it is ever built |
| SR-4 | The supported operator step: bring the pair back on a fresh, never-used group number | Yes (Codex: standalone pairs, same new number on every witness; Duet: never reuse the old number) |
| SR-5 | Build authorization | Defer |

Per-reviewer verdicts: Codex comment 8092668184, Duet `ba7d6887` (both at `3b91179c`).

## What it records

- Direction only. Nothing is built or authorized; O1 stays a PROPOSED design, to revisit if leaving HA becomes a
  supported automated transition.
- The gap stays open in code and is covered by the operator step in `docs/REPLICATION.md` ("Primary lease", "Not
  covered"): before a pair restarts without `--witness`, restart its witnesses without it (same state file); to
  bring it back under witnesses, use a group number those witnesses never used.
- Evidence (FACT-RUN, Duet's probe `experiments/duet_review_r41_r45_fixes/probes/pl6_671/stale_ready.py` plus a
  step): with the pair on a fresh group, an accepted-loss run is never promoted (async 2/2, sync 1/1); a pair
  returned with `--witness` on the fresh group reaches READY and fails over with no lost acknowledged write (2/2).
- Not yet run: re-entry together with AFR-R-56's restart-yield bootstrap (#683), once built.
