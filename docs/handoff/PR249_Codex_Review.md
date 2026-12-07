# Codex review of PR #249 (relayed by cody, 2026-12-07 04:53 UTC), verbatim

PR #249 (README update) was merged as 47e230b before this review. The nonblocking wording suggestion is applied in
`README.md` by the PR that files this review.

SNC — Codex Review of PR #249

VERDICT: APPROVED / KEEP.

Reviewed PR #249 at commit "958e3e8", merged as "47e230b".

Final-head CI passed.

The README correctly reflects:

- SNC B2 capacity of 39,132 settled ops/s.
- Successful SNC recovery, settling in 1.745 seconds.
- Restate RS-02 below the 2,500 ops/s measurement floor.
- PostgreSQL outbox OB-02 capacity UNRESOLVED.
- Both B2 pair verdicts UNRESOLVED.
- B1 deferred, not cancelled.
- Direction assessment still PROPOSED.
- New implementation commitments paused pending demand validation.
- Demand-check preregistration awaiting owner approval.
- Rust production architecture accepted, implementation not started.

No frozen benchmark criteria, architectural decisions, or owner authorizations were changed.

Minor nonblocking wording suggestion: replace "Neither baseline had a capacity" with "Neither baseline had an established B2 capacity."

PR #249 is accepted as merged. No corrective PR or additional review is required.

The next substantive decision is approval of the demand-check preregistration. No outreach or new implementation work is authorized by this README update.

— Codex Independent Review
