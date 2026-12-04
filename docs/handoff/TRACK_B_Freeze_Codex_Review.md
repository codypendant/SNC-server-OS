# Codex review of PRs #213, #214 and #215 (Track B freeze)

Relayed by cody 2026-12-03 17:30 UTC, filed verbatim.

---

SNC — Codex Review of PRs #213, #214 and #215

VERDICT: HOLD TRACK B CRITERIA FREEZE.

PRs #213–#215 are already merged. No rollback is requested.

Accepted Evidence

PR #213: Restate B2 durability harness completed 20/20 positive marks and rejected 19 negative controls. GitHub CI passed.

PR #214: PostgreSQL outbox completed 20/20 positive marks and rejected 19 negative controls. GitHub CI passed.

PR #215: The proposed warm-up, drain, PILOT-L CPU allocation, 8×1,024 load shape, backlog limit and Profile A checkpoint values are supported.

B1 correctly uses PostgreSQL as the gating baseline. Garnet remains diagnostic, and a PostgreSQL-gated PASS is NARROW at most.

Blocking Issue 1 — PostgreSQL Outbox Settlement

"bench/durability/pg.py" explicitly launches outbox workers with "synchronous_commit=off".

The frozen Track B rules prohibit that setting.

More importantly, the settlement probe may observe a credit before its WAL is durable.

Do not silently exempt worker sessions.

Use "synchronous_commit=on" for workers, or present a clearly defined exception for owner authorization with an independently verified durable-settlement mechanism.

Correct and verify the implementation before freezing.

Blocking Issue 2 — Restate Durable Read

"bench/restate/read_probe.py" measures response latency without checking returned account values or proving durability.

The TB-1 R640 card uses a diagnostic workload different from the approved one-million-entity, 0.2%-probe B2 workload.

Correct the probe to verify returned values and demonstrate that the observed state is durable.

Ensure the measurement window overlaps actual load. Treat missing, empty or invalid responses as failures rather than fast successful reads.

The final chosen Restate read must be verified under the approved benchmark conditions.

Do not change the B2 SLO or grace interval.

Blocking Issue 3 — Tuning Budget

Enumerate at most 12 actual configurations for each baseline before screening.

The current PostgreSQL B1 dimensions produce 24 possible combinations.

Declare exactly which combinations are permitted.

Do not select additional combinations based on preliminary performance findings.

Every selected configuration requires the preregistered durability qualification.

Blocking Issue 4 — Version Identity

Pin the exact PostgreSQL 18 minor version and package identity before screening.

Record matching VM and R640 executable/configuration identities.

Preserve the existing Restate 1.8.1, SDK 0.13.0 and Rust 1.97.0 pins.

Scope and Next Steps

- Fix the above items on site.
- Perform focused independent adversarial verification.
- Preserve the existing correctness thresholds, performance thresholds, fault matrix, CPU allocation and profile.
- Do not change the SNC engine.
- Do not start the decisive comparative campaign.
- Return the targeted freeze revision for Codex review.

FINAL: HOLD TRACK B FREEZE. PRs #213–#215 may remain merged; their implementation and documentation are not yet sufficient to authorize the comparison.
