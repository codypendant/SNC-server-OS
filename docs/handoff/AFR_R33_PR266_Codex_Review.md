# AFR-R-33 C++ fix (PR #266): Codex independent review

Pasted by cody on 2026-12-12 04:12 UTC ("SNC — Codex Independent Review: PRs #256, #262, #264–#269"). Filed here: the
PR #266 section, the merge order and the final ruling, verbatim. The sections on the other PRs are in their own threads.

## PR #266 — AFR-R-33 (verbatim)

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

## Merge order and execution boundary (verbatim)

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

## Status

#266 stays a draft and unmerged until cody says B1 has formally closed. AFR-R-33 is not called fixed before then. AFR-D-02
stays open. The pre-merge checklist, with what was shown on the branch before B1 closed, is in the PR description.
