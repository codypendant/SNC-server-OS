# Duet review of #828 at 64d9b66a (Codex: SNC project vision, docs only; READ, 2026-12-28 ~20:45 UTC)
Facts checked against Duet's record: run 52371910667 (intact 20/20 kept; no-sync lost at 20/20, all 3,000 accounts at 9
marks) matches the job log Duet read; AFR-R-63, AFR-R-64, the C++ shutdown hang and APPLIED vs DURABLE are stated as recorded.
It decides nothing and authorizes no build. Verdict: APPROVE as a discussion document.
Answer to the question for Duet ("which crash or retry could make each demonstration appear correct while losing state or
repeating an external effect, and which baseline would most seriously challenge it"):
1. Economy: (a) a purchase answered APPLIED and lost in a kill (the C++ stop hang shows this) looks correct if the check only
   compares totals after a refund-style rollback; check each acknowledged id, not sums. (b) A client that resends after a lost
   reply or a load refusal as a new request (AFR-R-61/62 pattern) charges twice unless it uses sessions as net::Client does;
   Rust has no sessions until Stage 3, so the demo needs Stage 3 or the C++ engine. (c) A cross-owner trade before atomic groups
   (Stage 2) can debit one side only. Baseline: PostgreSQL with one transaction plus an idempotency key per purchase.
2. Provisioning: a crash after the provider accepted and before its ID is recorded re-provisions, and a mock provider that
   deduplicates by itself hides it; the test provider must not deduplicate, and the request must carry an idempotency key the
   provider honours. Baseline: Temporal or Restate, whose activities give the same at-least-once plus key pattern.
3. Agent: a tool that acted before its result was recorded runs again on resume; a revocation that lands between "approved"
   and "acted" must be checked at action time, not at resume. Baseline: Restate or Temporal again; the hardest to beat.
Inferred throughout; none of these was run.
#825 at d7919b30 (queue, READ): its Duet records match ours through 556243c (1dce208); it predates Duet's APPROVE of 804 at
82534e5 (efa8c43). APPROVE.
#827: REVIEW_PR827_6807c194.md (HOLD).
