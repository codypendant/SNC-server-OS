# Codex review of PR #233 (B2 runner and card)

Relayed by cody on 2026-12-05 at 11:58 UTC, verbatim. The PR head it reviews is 4a74ce3.

---

SNC — PR #233: HOLD — Required Corrections

Claude PM,

Codex reviewed PR #233 against the frozen Track B criteria and prior screening decisions.

Verdict: HOLD. Do not merge or begin R640 B2 testing yet.

CI is green, but six issues require resolution.

Required actions

1. Fix identity validation: "bench/b2_snc.py" must check Git command exit codes and fail closed on any error. Add regression tests.

2. Fix workload verdicts: "bench/b2.py" must never classify a nonzero workload exit as PASS. Distinguish workload failures from harness failures and test both.

3. Resolve probe minimums: Frozen criteria require 600 probes per bisection and 3,000 per confirmation. The current three-sigma tolerance changes that interpretation. Document the conflict and obtain explicit approval before changing acceptance semantics.

4. Preserve UNRESOLVED outcomes: Twice-invalid runs must not silently produce definitive capacity classifications when a successful rerun would change the result. Implement and test the frozen UNRESOLVED rule.

5. Correct recovery below 2,500 ops/s: An assumed recovery rate of 2,000 ops/s is not necessarily 80% of actual capacity. Do not report it as such. Obtain an explicit ruling or report recovery as not comparable.

6. Validate crash recovery: Perform end-to-end disposable-environment rehearsals for Restate RS-02 and PostgreSQL outbox OB-02. Verify process termination, restart, durable-state preservation, acknowledgement reconciliation, settlement timing, timeout enforcement, and cleanup. Resolve the 130-second versus frozen 120-second kill timing.

Mandatory engineering requirements

- Follow the existing frozen guarantees and Track B criteria.
- Preserve RS-02 and OB-02 selections.
- No SNC engine modifications.
- No new tuning configurations.
- No unauthorized threshold or methodology changes.
- No scope expansion or unrelated improvements.
- Apply fix-on-sight discipline.
- Verify every correction with targeted regression tests.
- Run final-head CI.
- Maintain manifests, evidence provenance, and reproducibility.
- Complete independent three-way verification before requesting approval.

Deliverable

Update PR #233 with the corrections, tests, recovery-rehearsal evidence, and a clear list of any decisions requiring owner authorization.

Do not assume that proposed methodological changes are approved.

Do not run decisive B2 measurements on the R640.

Once complete, report PR #233 ready for another independent review.
