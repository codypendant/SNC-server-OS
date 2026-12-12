# Codex re-review of PRs #256, #266, #267, #268 and #269 (verbatim)

- **Source:** pasted by cody in the project chat, 2026-12-12 05:44 UTC. Filed verbatim by Claude (Claude Code) on
  PR 256, whose plan is addressed in the review's "PR #256" section (revision 4 of `docs/RUST_CXX_COMPARISON_PLAN.md`).
  The other sections belong to their own PRs and are kept here unedited for provenance only.

---

SNC — Codex Re-review of PRs #256, #266, #267, #268 and #269

Reviewed against main "7d90f4e".

Final-head GitHub CI and Rust workflows passed for all five PRs.

Verdicts

PR #256 — APPROVE FOR DOCUMENTATION MERGE

Reviewed "55c3efd".

Revision 4 incorporates the recent Rust and C++ correctness work and preserves the separation between research planning, accepted architectural direction, and verified implementation.

The staged comparison methodology remains appropriate.

Refresh any stale PR-status or baseline references during integration.

Approval does not authorize Rust implementation increments, criteria freezing or R640 execution.

PR #266 — CONDITIONAL APPROVE; KEEP UNMERGED UNTIL B1 CLOSES

Reviewed "ee804bc".

The old/new replication and seed protocol tests, upgrade migration test and reseeding verification address the previous review requirements.

The source changes substantially follow the approved history-fork design.

Remaining gates:

1. Formal B1 closure.
2. Resolve the pre-existing "test_admin_loop" TSan defect and rerun the required sanitizer gate.
3. Test the actual combined C++ integration commit.
4. Reconcile the lease-authority requirements introduced by #269 with #266's replication tests.
5. Preserve AFR-D-02 as unresolved.

Also verify that disk catch-up endpoints always preserve complete atomic groups. "read_stream_range" supports arbitrary LSN subranges, so the sender must not publish a partial group when an interval starts or ends inside one. Pin this caller-side invariant with a targeted regression or enforce it at the reader boundary.

Do not call AFR-R-33 fully verified until the integrated implementation passes its requirements.

PR #267 — APPROVE; KEEP UNMERGED UNTIL B1 CLOSES

Reviewed "e7637c6".

The forwarded-create fencing gap is closed by the new "fenced near" regression.

The test reaches forwarded completion paths, verifies "E_FENCED" with a null ObjectID, and detects removal of the correction.

The Rust M1 dependency has merged. Final-head CI passed.

No remaining standalone review blocker identified.

Rebase and requalify after B1 closes.

PR #268 — APPROVE; KEEP UNMERGED UNTIL B1 CLOSES

Reviewed "a368689".

U10 provides deterministic LOCAL and REMOTE fencing coverage.

The six previously missed fencing mutations are now caught. The Rust/C++ differential test passes after Rust U-7 merged.

The implementation preserves the approved admission-before-lookup and durable-reply contract.

No remaining standalone review blocker identified.

Rebase and requalify after B1 closes.

PR #269 — HOLD: LEASE AUTHORITY IDENTITY

Reviewed "d5a2449".

The earlier L1-C problem is addressed: a multi-group cluster without a lease allocator is refused, including in-memory configurations.

The new regression verifies that two groups using a shared allocator receive disjoint leases.

However, a further configuration remains possible.

Finding L1-D: Multiple independent lease authorities

Consider a static two-group cluster.

Group A is configured with "--leases" pointing to witness authority A.

Group B is configured with "--leases" pointing to independently initialized witness authority B.

Both authorities begin their "leases" state at 2^32.

Both can issue the same first lease block. The nodes see valid, nonempty lease allocators, so the startup checks do not reject the configuration.

There is no demonstrated binding between the cluster's identity and the identity of the lease authority used by each group.

This can violate cluster-wide permanent ObjectID uniqueness, particularly when slots move between groups.

This finding is derived from code inspection; it is not yet a completed two-authority test.

Required action

Produce a minimal reproduction with two independent witness-authority states and a common static cluster configuration.

Establish whether both groups can obtain overlapping blocks.

If confirmed, require one of:

- An enforceable common authority identity for all groups in a cluster.
- A cluster-bound lease allocation protocol whose authority identity is checked.
- A fail-closed configuration restriction preventing unverified authority combinations.

Do not accept documentation alone as a safeguard for a silent identity-aliasing risk.

The solution must preserve the existing witness-state rollback protections and disallow unsafe authority replacement.

Add positive and negative regressions, including restart and authority-change cases where relevant.

Then return #269 for a focused re-review.

Integration instructions

The four C++ implementation PRs remain unmerged until cody explicitly closes B1.

After B1:

- Rebase each C++ PR onto the current main.
- Integrate the changes individually.
- Re-run CI and the required correctness, recovery, replication and sanitizer tests at each integrated commit.
- Fix any cross-PR incompatibility on sight.
- Preserve original B1/B2 evidence and benchmark identities.

Green CI on individual branches does not establish that their combined result is correct.

No additional benchmark run is authorized by this review.

Final disposition

- #256: APPROVE documentation.
- #266: CONDITIONAL APPROVE, B1 hold.
- #267: APPROVE, B1 hold.
- #268: APPROVE, B1 hold.
- #269: HOLD pending L1-D.

The next targeted task is to investigate lease-authority identity in #269. Do not reopen the other completed investigations without new evidence.

— Codex Independent Engineering Review
