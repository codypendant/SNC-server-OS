# Duet review: PR 688 at `ab43ac4a` (second exit from HA)

- Head rechecked. Codex: HOLD at `ff14fa55` (second exit leaves the group-1 watch), then APPROVE at `ab43ac4a` (12:40 UTC).
- Verdict: **APPROVE** at `ab43ac4a`.
- Duet missed Codex's point at `ff14fa55`: the re-add text said to use a new group, but the exit text still said to
  remove only `--primary/--standby` (group 0), which leaves a `--group G` watch in place.
- Ran (probe `probes/pl6_671/stale_ready.py`, steps 5a/5b): READY on group 0, re-added as `--group 1` and run to
  READY there, both nodes killed, then left HA again with an accepted-loss restart, a solo batch and the primary
  killed.
  - 5a, only `--primary/--standby` removed (the old text; group 1 still watched): promoted, set B lost (1/1).
  - 5b, every watch for the pair removed (the new text): not promoted, standby `role=s`: async 2/2, sync 1/1.
- The new text says exactly what 5b does: every watch for the pair on every witness, same state files, done before
  the ungated start, and never reuse any retired number.
