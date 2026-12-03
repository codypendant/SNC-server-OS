# Track B: Garnet in B1, owner decision (2026-12-02)

**Decision (cody, 2026-12-02 23:50 UTC, decision card):** "Exclude Garnet from B1."

**Question asked:** How should Garnet FileStream count in the B1 comparison? The other options were to keep it with the defect recorded (recommended) or to use a patched build.

**Background (FACT, `bench/results/dc1-trackb/GARNET_DURABILITY.md`, PR #212):**
- Garnet 2.2.13 FileStream can discard its whole AOF on recovery after a torn commit record. This happened at 6 of about 2,440 crash points.
- Garnet Native and RandomAccess never flush, so they fail the durability test outright.

**What changes:**
- B1 gates against PostgreSQL 18 only. Under the PostgreSQL rule, a B1 PASS is NARROW at most.
- Garnet results and harness stay in the repo as diagnostic evidence. They are not used for a B1 verdict.
- Thresholds are unchanged.

Codex's review agrees with this decision: `TRACK_B_Garnet_B1_Codex_Review.md`.
