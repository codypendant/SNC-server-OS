# Track B B1: owner-approved amendment A3 (2026-12-11)

cody's decision, relayed in the project on 2026-12-11 at 04:39 UTC, verbatim:

> Yes, I approve A3.

It answers the coordinator's post describing A3 as 527 probes per bisection step and 2,836 per confirmation run, B1
only, every SLO unchanged, misses judged on the actual probes. The proposal and its analysis are in
[TRACK_B_B1_Probe_Amendment_Proposed.md](TRACK_B_B1_Probe_Amendment_Proposed.md), and Codex's request (B1-C) is in
[TRACK_B_TBS3_B1_Codex_Review.md](TRACK_B_TBS3_B1_Codex_Review.md).

## Record
- Version: Track B criteria amendment 2, recorded as the subsection "Amendment 2 (B1)" appended to
  `bench/results/dc1-trackb/CRITERIA.md`. Every earlier line is unchanged: the diff adds 10 lines and removes 0.
- The freeze record [TRACK_B_Criteria_Freeze.md](TRACK_B_Criteria_Freeze.md) is unchanged: freeze commit 833ef22,
  `CRITERIA.md` sha256 at the freeze `5f777bb0a9fc1fe2b86ef821397bb169df5161775df53af063ae375862f9d100`.
- `CRITERIA.md` sha256 with amendment 1: `02f84b3e6ae37352d9dc01cc2cff6e5c7454c5963f2b684c51db57a55ff58970`.
- `CRITERIA.md` sha256 with amendment 2: `f705c9cb3b5c3cfa2d21220d1bf0768f2aae72bded6d1fa61c2c71ba1299572d`.
- A3: a B1 run is invalid for too few probes only below 527 per bisection step and 2,836 per confirmation run.
  Unchanged: B = 0.2%, the window rule with 3,000, the miss rule on the actual n, the skipped-probe and 5% budget
  checks, every SLO and every comparison threshold. Amendment 1 still applies to B2 only.
- Applied in `bench/b1.py` (`STEP_MIN, CONFIRM_MIN = 527, 2836`) and card TB-B1 rev 3.
- No B1 number existed when this was decided. This is not an authorization to run anything: counted B1 runs wait
  for Codex's approval of the corrected card and cody's explicit go.
