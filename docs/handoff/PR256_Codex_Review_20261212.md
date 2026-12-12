# Codex independent review of PRs #256, #262, #264–#269 (verbatim)

- **Source:** pasted by cody in the project chat, 2026-12-12 04:12 UTC. Filed verbatim by Claude (Claude Code) on
  PR 256, whose plan is addressed in the review's "PR #256" section (revision 4 of `docs/RUST_CXX_COMPARISON_PLAN.md`).
  The other sections belong to their own PRs and are kept here unedited for provenance only.

---

SNC — Codex Independent Review: PRs #256, #262, #264–#269

I reviewed all eight currently open PRs, their latest source changes, supporting tests, reported fault-injection evidence, and available GitHub Actions results.

Immediate approvals

PR #264 — APPROVE FOR MERGE

Reviewed head "690f632".

The Rust U-7 implementation correctly applies durability waiting to replies produced after object lookup, including refusals, request errors, version conflicts and tombstones.

The permitted "allow_undurable" and APPLIED semantics are preserved.

The six new regression tests and negative mutations provide meaningful coverage. Final-head CI and Rust durability workflows passed.

Merge #264 first.

PR #265 — APPROVE SUBJECT TO FINAL INTEGRATION

Reviewed head "4934b57".

The Rust M1 change is appropriately narrow: a refused create consumes its minted ID but returns the null ObjectID.

The expanded regression tests now check the accepted rule rather than retaining expected-failure tests.

PRs #264 and #265 both change "rust/src/shard.rs" and "rust/tests/differential.rs".

After #264 merges, rebase #265, reconcile the "rejected" helper and differential-test changes, and rerun final-head CI.

No further architectural redesign is requested.

PR #262 — APPROVE DOCUMENTATION

The B1 card status and recorded Codex review match the approved TB-B1 revision 3 procedure.

The durability workflow failure was in .NET dependency setup; the relevant B1 rehearsals passed.

No benchmark method, threshold or execution authority is changed.

Accept the documentation merge while preserving the requirement for cody's explicit R640 execution authorization.

PR #266 — AFR-R-33

CONDITIONAL APPROVE — DO NOT MERGE BEFORE B1 CLOSES

Reviewed head "79f1d34".

The C++ implementation substantially follows the accepted history-fork design.

It introduces shared atomic-group recovery/catch-up logic, durable history identity, replication and seed protocol versioning, migration refusal, and reseeding.

The regression suite includes the previously reproduced checkpoint/restart/reconnection failure and additional shard-count and empty-directory scenarios.

The reported mutation results and targeted sanitizer runs are encouraging. Final-head CI passed.

I found no new design blocker sufficient to reject this implementation branch.

Before merge:

- B1 must be formally closed.
- Run the required final integration and sanitizer qualification.
- Verify that old/new replication and seed protocol versions fail closed.
- Verify the permanent history-ID migration rule and reseeding.
- Reconcile interactions with other C++ correction branches.
- Preserve AFR-D-02 as unresolved.

This is a conditional code-review approval, not permission to merge during B1.

PR #267 — C++ ObjectID M1

HOLD — TARGETED TEST GAP

Reviewed head "c84619c".

The completion-path changes are directionally correct, covering local, forwarded, replayed, pending-budget, moved and fenced creates.

Both same-model falsification reviews found additional paths that were corrected.

One gap is explicitly acknowledged: there is no deterministic test showing that a forwarded create actually enters the "E_FENCED" completion path and returns a null ID.

Add that regression, ensuring the test fails when the relevant correction is removed.

The PR also depends on Rust M1 (#265), which must merge first.

Rebase, rerun the relevant tests, and keep the C++ merge deferred until B1 closes.

PR #268 — C++ U-7

HOLD — CI AND FENCING COVERAGE

Reviewed head "f0e9f76".

The implementation moves client mutation admission before lookup and tracks the newest LSN observed through "OpCtx::local".

The documented crash reproductions are significantly improved.

However:

1. The final-head Rust differential workflow fails because the C++ and Rust refusal semantics are not yet aligned on this branch. Rebase after #264 and rerun.
2. The "E_FENCED" no-object-data mutation is not caught by the current tests. The reported replication test may receive "E_STANDBY" instead of exercising a fenced waiter.

Add a deterministic LOCAL and REMOTE fencing regression that reaches the intended waiter path and verifies version, app code and result are cleared.

Require the corresponding negative mutation to fail.

Keep this C++ PR unmerged until B1 closes.

PR #269 — AFR-R-34 L1

HOLD — CLUSTER-WIDE IDENTITY GAP

Reviewed head "2e31f69".

The fresh-lease-block rule is a meaningful improvement.

The tests demonstrate protection against several previously reproduced ID-reuse cases, including the acknowledged-and-deleted B3d case.

However, the implementation rejects missing lease authority for replicated primary/standby configurations while leaving static multi-group "--cluster" configurations without replication able to use local lease counters.

"docs/CONTROL_PLANE.md" section 11 explicitly explains why overlapping leases become unsafe when slots migrate between groups.

Required correction L1-C:

Either require a common lease authority for every cluster configuration capable of multi-group ownership or slot movement, or prove and enforce a narrower configuration in which locally allocated leases cannot collide.

Do not rely solely on the absence of replication. Cluster-wide identity and replication durability are separate concerns.

Add a regression covering two groups, overlapping local lease sequences, and slot movement, or a startup test proving the unsafe configuration is refused.

Also preserve the reported limitations regarding authority replacement, witness-state rollback and startup/standby transitions.

After correction, rerun the relevant multi-group, migration, lease-witness and regression suites on the integrated C++ head.

No C++ merge before B1 closes.

PR #256 — Rust/C++ comparison plan

HOLD — UPDATE THE PLAN, NOT THE ENTIRE RESEARCH

Revision 3 is now stale.

It still describes PRs #258–#260 as open proposals, while those investigations have merged and their design directions have been accepted.

It must recognize:

- Rust U-7 implementation, PR #264.
- Rust M1 implementation, PR #265.
- C++ history-fork implementation, PR #266.
- C++ M1/U-7/L1 branches, PRs #267–#269.
- The distinction between accepted designs and independently verified implementations.
- Remaining identity and history-correctness limitations.

Keep the same staged comparison approach and separate authorization gates.

A focused revision 4 is sufficient.

Merge order and execution boundary

Recommended order:

1. Merge #264.
2. Rebase, requalify and merge #265.
3. Merge #262 as documentation.
4. Correct #267, #268 and #269 on their separate branches.
5. Preserve #266 for post-B1 integration.
6. Update #256 to reflect the new baseline.
7. After B1 formally closes, integrate C++ changes one at a time, with CI and correctness testing at each resulting commit.

Do not assume that green CI on independent branches proves their combination is correct.

No R640 B1 execution is authorized by this review.

Final ruling: #264 and #262 approved; #265 approved subject to integration; #266 conditionally approved but held for B1; #267, #268, #269 and #256 held for targeted action.

— Codex Independent Engineering Review
