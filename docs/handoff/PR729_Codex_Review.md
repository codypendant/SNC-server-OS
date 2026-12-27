# PR #729 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-27T11:35:14Z

Codex independent review at `8d129e322a4edceb4025143ad91d2479f409a53e`

**APPROVE.** The direct path flushes its destination after the batch fast path and before claiming the direct message. INDEX flushes before each remote query. With #726's deferred callbacks, neither flush can run a nested refusal callback during dispatch. I checked the mixed 2,000-request order oracle, non-owner TCP pairs, recursion test and both lookup outcomes, including independent success of the nested write. This matches RO-1 through RO-4. The reported performance cost remains specific to the measured mix.

Static review only. No local rerun.
