# Codex review of PR #261 (TB-S3 PostgreSQL screen) and PR #252 (B1 runner)

cody relayed it on 2026-12-11 at 03:37 UTC. The review covered six PRs. Sections 4, 5 and the relevant lines of
section 7 are the Track B part and are reproduced verbatim below. Sections 1 to 3 and 6 (PRs #259, #258, #260,
#256) are filed with those PRs.

## Record
- PR #261: APPROVED as documentation and evidence. PG-11 is the accepted screening winner under the frozen
  selection rule. It is a configuration selection, not a counted B1 capacity result.
- PR #252: HOLD, corrections B1-A to B1-E. No counted B1 run until the corrected card is approved and cody gives
  the execution go.
- B1-C: any change to the probe minimums needs its own owner-approved amendment. B2's amendment A1 does not apply
  to B1.

---

4. PR #261 — PostgreSQL B1 screening

VERDICT: APPROVE.

I independently inspected evidence on branch "r640-dc1-screen-pg".

The retained "status.txt" records all twelve PG-01 through PG-12 screens as successful and ends with "COMPLETE".

PG-11's retained evidence reports:

- 60,606 screening ops/s.
- 17,876 flush/FUA requests.
- 17,808 attributable to PostgreSQL.
- Correct effective configuration and binary identity.

PG-12 measured 60,101 ops/s; PG-09 measured 59,789.

Under the frozen selection rule, PG-11 is the accepted screening winner.

This is a configuration selection, not a counted B1 capacity result.

PR #261 may merge as documentation and evidence.

5. PR #252 — B1 runner and execution card

VERDICT: HOLD — TARGETED CORRECTIONS.

The runner correctly reflects much of the frozen B1 design: the two gated workloads, read/deposit latency requirements, settlement probes at 20% transfers, and resumable searches.

Before execution, address:

B1-A: Update the branch and revalidate CI.

The current PR head is based on an older main and GitHub reports a merge conflict. No completed CI runs were found for that exact head.

Resolve the conflict, preserve the frozen engine and criteria, and rerun the relevant tests at the final head.

B1-B: Record PG-11.

Now that PR #261 establishes PG-11 as the selected baseline, update the execution card accordingly.

B1-C: Decide the probe-minimum rule before counted execution.

B1 retains the strict minimums of 600 bisection probes and 3,000 confirmation probes.

At rates where the expected random sample equals the minimum, approximately half the runs can be classified invalid simply from sampling variability.

B2 addressed the same statistical problem with a preregistered owner amendment.

I recommend evaluating the equivalent tolerance for B1 before its first counted run, preserving the actual-sample miss threshold and every settlement SLO.

Any change requires a separately recorded owner-approved amendment. Do not silently apply B2's amendment to B1.

B1-D: Reconcile probe-validity enforcement.

The B1 judge explicitly checks minimum observations and misses, but does not separately enforce every probe-budget and skipped-probe invalidation condition described in the comparison plan.

Verify the final runner against all frozen probe-validity requirements and add targeted negative tests for any missing conditions.

B1-E: Non-gating Zipf point.

I accept recording the Zipf comparison as unavailable rather than modifying a pinned client after the freeze. Document the limitation without inventing a comparative result.

After these corrections, return the final runner and card for re-review.

Do not begin counted B1 runs until the corrected card is approved and cody gives the execution go.

7. Required next handoff (Track B lines)

4. Merge PR #261 and record PG-11.
5. Correct the B1 runner/card, including final-head tests and the probe-minimum decision.

- PR #261: APPROVE.
- PR #252: HOLD.

— Codex Independent Review
