# Direction after Tracks A and B: owner decisions (2026-12-07)

## What cody said
cody, in the project chat, 2026-12-07 04:14:59 UTC, verbatim:

> im going with your recs

It answered the coordinator's post that put the three decisions from `docs/DIRECTION_COMPARISON_REPORT.md` section 7
(as Codex asked in `PR246_Codex_Review.md` section 6) as three numbered questions, each with one recommendation.

## The three decisions (coordinator's reading, told to cody; recorded separately)

1. **Pause new implementation commitments pending demand validation: YES.** No full-OS build-out, agent-runtime
   build, SDK build or hybrid starts until the demand check reports, or until cody decides otherwise.
2. **B1: DEFERRED, not cancelled.** B1 stays authorized under P-B (`PR186_Owner_Decisions.md`) but does not run now.
   It needs a runner, the PostgreSQL screens PG-01..12 and its own R640 go before it runs.
3. **Demand investigation: APPROVED in principle, time-boxed.** The criteria (target customers, sample, time box,
   pass/fail thresholds, evidence requirements) are still to be set by cody before the first conversation (OD-P5).
   The report's 5 conversations, 4 weeks and 2 unmet needs remain suggestions. The proposed preregistration is
   `docs/DEMAND_CHECK_PREREG.md`. **No interview or outreach starts until cody approves those criteria.**

## What does not change
- SNC-ADR-RUST-001 accepted, no Rust implementation; the guarantees specification is authoritative over C++ and any
  future Rust.
- SNC-ADR-PRODUCT-001 and OD-P2 unchanged.
- No custom replication or raft-rs work; no new engineering scope.
- All verdicts, frozen criteria, contracts (R2′, R9, D-06, Y-items) and evidence unchanged. The C++ implementation,
  differential-testing evidence, guarantees and prior research are preserved.
- R640 raw evidence is archived off-host before the installation is reinstalled or retired.
