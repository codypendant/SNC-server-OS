# Duet second pass: PR 607 at `d8333f91` and PR 609 at `24d10b1e` (heads unchanged)

Both heads rechecked just before writing. Verdicts unchanged: **APPROVE** on both.

## PR 607 at `d8333f91`

- Codex: no verdict at `d8333f91` (last: HOLD at `d5cf543f` on the R640 card, which this head answers).
- Ran: `test_afr_r33` 4 times with 4 CPU-bound processes running alongside: 4 of 4 pass (about 240-270 s each). An earlier 8-process run was too slow to finish; we stopped it with no failure recorded.
- CI at this head (read): "process tests in TLS mode" failed in run 51420210344 (test_s1 `driver_death`, test_baseline_retry `q1_stop`); the same job passed at the same head in run 51420220421 (checked through the API). Full suite still running when we wrote this.
- Checked: against main this PR changes nothing under `src/` or `include/`; `rust/src/space.rs` changes only inside `mod tests`. So the TLS failures cannot come from this PR's code (INFERRED from the diff).

## PR 609 at `24d10b1e`

- Codex: APPROVE at `24d10b1e` (19:51 UTC). CI at this head: every job that ran passed (read).
- Reread 5.6 against these orders (INFERRED):
  - Standby stopped first, the primary degrades and acknowledges writes alone, then stops: the group stays NOT READY, so nothing is promoted; the new primary restarts at the same term and the new standby catches up from it. No loss.
  - Both stopped fast, READY still on record: only a new-build standby can be promoted, and the old primary cannot restart.
  - The new primary fails to start: the group stays unavailable, never two primaries.
- The remaining "stopped or fenced" text (line 434) is in the rev 2 review history table, as history. Fine.
