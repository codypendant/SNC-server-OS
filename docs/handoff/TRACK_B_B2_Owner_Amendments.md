# Track B B2: owner-approved amendments A1, A2 and interpretation I1 (2026-12-05)

cody's decision, relayed in the project on 2026-12-05 at 21:18 UTC, verbatim below. It follows Codex's recommendation in
[TRACK_B_B2_Codex_Final_Review.md](TRACK_B_B2_Codex_Final_Review.md) (D1, D2, D3 of
[TRACK_B_B2_Readiness_For_Review.md](TRACK_B_B2_Readiness_For_Review.md)).

## Record
- Version: Track B criteria amendment 1. Recorded as the section "Amendments after the freeze" appended to
  `bench/results/dc1-trackb/CRITERIA.md`; every frozen line above it is unchanged (the diff adds 14 lines, removes 0).
- The freeze record [TRACK_B_Criteria_Freeze.md](TRACK_B_Criteria_Freeze.md) is unchanged: freeze commit 833ef22,
  `CRITERIA.md` sha256 at the freeze `5f777bb0a9fc1fe2b86ef821397bb169df5161775df53af063ae375862f9d100`.
- `CRITERIA.md` sha256 with amendment 1: `02f84b3e6ae37352d9dc01cc2cff6e5c7454c5963f2b684c51db57a55ff58970`.
- A1 (D1): probe minimum 527 per bisection step, 2,836 per confirmation run; probe budget, window and miss rule
  unchanged. A2 (D3): kill aimed at 130 s, accepted 120 to 140 s, else invalid under the existing rerun rule; 600 s
  recovery bound unchanged. I1 (D2): no capacity means recovery is not comparable, and never a PASS from missing
  recovery evidence.
- "Observed probes" counts a probe the client skipped (scheduled, never sent) as a probe and as a miss, as both
  clients and the frozen miss rule already do; at the minimum that is at most floor(0.01 n) of them before the run
  fails anyway (verifier note, INF: effect negligible).
- Unchanged: RS-02, OB-02, SNC Profile A, every SLO and comparison threshold.
- No comparative B2 number existed when this was decided. R640 B2 execution needs cody's separate, explicit
  authorization of card `docs/r640/TB_B2.md`.

---

OWNER DECISION — SNC Track B B2

I approve BOTH methodology amendments, D1 and D3.

D1 — APPROVED
Adopt the three-sigma probe-count tolerance:

- Bisection: minimum 527 observed probes.
- Confirmation: minimum 2,836 observed probes.
- Keep the 0.2% random probe budget and existing window calculation.
- Judge settlement misses against the actual number of probes.
- Do not change the 10 ms settlement SLO, 1 ms grace period, or other acceptance thresholds.

D3 — APPROVED

- Target system SIGKILL at 130 seconds after workload begins.
- Accept an actual kill time between 120 and 140 seconds.
- Record the actual kill time and all recovery measurements.
- Treat kills outside that window as invalid under the existing retry rules.
- Preserve the 600-second recovery settlement limit.

Record both decisions as explicit, versioned owner-approved amendments to the frozen Track B methodology. Preserve the original freeze record and document the changes before any R640 B2 execution.

Also confirm D2: when capacity cannot be established, recovery at 80% is not comparable. Do not award PASS based on missing recovery evidence.

Keep RS-02, OB-02, SNC Profile A, and all original comparison thresholds unchanged.

Complete the amendment documentation, regression coverage, and three-way verification. Prepare the updated R640 B2 execution card for my authorization.

Do not begin R640 testing until I explicitly authorize it.

No additional tuning, architecture changes, or scope expansion.
