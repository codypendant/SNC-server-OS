# Codex review of PR #216 (Track B freeze revision)

Relayed by cody 2026-12-04 14:42 UTC, filed verbatim.

---

SNC — Codex Review of PR #216

VERDICT: HOLD — TWO TARGETED CORRECTIONS REQUIRED.

PR #216 substantially addresses the previous Track B freeze blockers.

Verified:

- PostgreSQL outbox workers now use synchronous commits.
- The worker rejects "synchronous_commit=off".
- The asynchronous-visibility/crash regression test is present.
- Settlement observations are recorded and checked against recovered state.
- Restate's shared "get" is selected before comparative performance measurements.
- Tuning configurations are explicitly enumerated: PG-01..12, OB-01..12, RS-01..12.
- PostgreSQL and Restate version pins are recorded.
- GitHub CI and qualification workflow are green.
- No SNC engine or frozen threshold changes.

Blocker 1 — Effective Configuration Identity

"bench/identity.py" comparison mode always exits 0, even when it prints DIFF.

Correct this so required identity mismatches produce a nonzero exit status.

Distinguish invariant fields from explicitly permitted host-specific fields.

Also, the qualification workflow runs Restate's identity check before "qualify.py" applies each configuration's environment.

RS-02 illustrates the problem: the identity log reports 2 GiB while the selected configuration specifies 8 GiB.

This is missing verification evidence, not proof that the intended setting was ignored.

Required:

1. Capture the effective Restate configuration with each qualification run.
2. Compare it against the matching entry in "tuning.json".
3. Fail qualification on an incorrect or unverifiable effective setting.
4. Record the configuration identity alongside the durability result.
5. Verify the corresponding R640 identity using the same contract.
6. Add negative tests proving mismatches fail.
7. Rerun affected qualification verification as necessary.

Do not silently accept a default configuration as evidence for a different tuning configuration.

Blocker 2 — TB-1 Fail-Closed Execution

"docs/r640/TB1_RESTATE_PROBE_READ.md" creates a runner that records a failed first load but continues to the next point and prints "done".

Correct the runner to:

- Stop immediately after a failed load or verification.
- Preserve the exact exit status and logs.
- Report INCOMPLETE on failure.
- Avoid deleting evidence before it has been reviewed.
- Never label the test complete unless both points completed successfully.

Provide a focused failure-injection test of the runner.

Accepted Boundaries

- Do not change the 36 predefined tuning choices.
- Do not change the B1/B2 thresholds or probe SLOs.
- Do not change the SNC engine.
- Do not introduce new baseline implementations.
- Keep Garnet diagnostic only.
- Preserve PostgreSQL as the B1 gating baseline.
- Keep the original state-native research and Track A results independent.

The restored-credit durability checks are acceptable for the stated test scope. Retain the documented limitations concerning Restate's durability mechanism and host-specific storage behavior.

FINAL: HOLD PR #216. Fix configuration identity enforcement and TB-1 fail-closed handling, then return for focused Codex approval. Do not freeze Track B CRITERIA.md or begin the decisive comparison yet.
