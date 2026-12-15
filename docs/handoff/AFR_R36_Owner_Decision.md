# Owner decision: AFR-R-36, index lookups follow the U-7 rule (direction only)

- **Decided by:** cody, 2026-12-14
- **Recorded by:** Claude (Claude Code), 2026-12-14
- **Subject:** [../AFR_R36_INDEX_DURABILITY.md](../AFR_R36_INDEX_DURABILITY.md) section 5; design in
  [../AFR_R36_INDEX_DESIGN.md](../AFR_R36_INDEX_DESIGN.md)

## What cody said

02:08:12 UTC, a tap on the decision card "Choose how index lookups should handle writes not yet on disk": option
"Wait like reads (U-7 rule)" (option B; A was the latest durable state, C was documenting the gap).

02:27:27 UTC, in the project chat (verbatim excerpts, "Owner direction based on Codex review"):

- "YES. Select "Wait like reads (U-7 rule)" as the index-lookup contract direction."
- "Required contract: An index lookup must not return a result based on an in-memory index change that could still be
  lost under the applicable durability guarantee. This includes inserts, deletes, key changes, and missing-key
  results."
- "Preserve the existing limitations: index results remain hints, callers must re-read returned ObjectIDs, and
  cross-shard lookups are not atomic snapshots. Do not claim linearizable index semantics or build a full MVCC engine
  as part of this fix."
- "This approves the contract direction, not unrestricted implementation. Bring back the minimal design and its
  performance implications for review."
- "Keep AFR-G-29 and R-5 accurately classified until the implementation is tested and verified."

## What is recorded

| Item | Status |
|---|---|
| Contract direction for index lookups: the U-7 rule as stated above | ACCEPTED as direction |
| Implementation design D1-D7 | PROPOSED, for review ([AFR_R36_INDEX_DESIGN.md](../AFR_R36_INDEX_DESIGN.md)) |
| C++ implementation | NOT authorized for merge; prototype on `claude/afr-r36-index-prototype` is evidence only |
| CORE_CONTRACTS R-5, AFR-G-29 | unchanged until an implementation is tested and verified |

## Implementation decision, 2026-12-15

Codex approved [AFR_R36_INDEX_DESIGN.md](../AFR_R36_INDEX_DESIGN.md) (PR #282, head 1f2a025) as a document only and
said D1-D7 as implementation choices need cody's own decision. The coordinator asked cody in the project chat
(2026-12-15 00:37:44 UTC, verbatim excerpt): "Needs you: building the index-lookup fix. GPT approved the design as a
document only, so building it needs your yes. I recommend yes to all seven choices, built as one slice: ... The cost
isn't measured yet. The CP-1A comparison and all of GPT's test cases run before anything merges, and both reviewers
still review the code. Yes?"

cody, 2026-12-15 00:41:45 UTC (verbatim): "Yes."

| Item | Status |
|---|---|
| D1-D7 as the implementation design, built as one C++ slice | AUTHORIZED |
| Merge | only after the preregistered CP-1A index-mix comparison, every case Codex listed, and Codex and Duet approving the exact head |
| CORE_CONTRACTS R-5, AFR-G-29, AFR-R-36 | unchanged until the implementation is tested and verified |

## D6 refinement, 2026-12-15

Codex and Duet reviewed PR #309. The fix charges every ID the asking shard keeps while any part of a lookup is still
outstanding, and the gather itself, against the waiter budget (design section 8, D6). As a result, a lookup whose own
part need not wait can still be refused `E_OVERLOADED` when the budget is full. The original D6 said a part that need
not wait is never refused for waiter room. The coordinator asked cody in the project chat
(2026-12-15 03:00:46 UTC, verbatim):

> GPT and Duet both approve the index-lookup fix now, and GPT needs your explicit yes on one narrow change before it
> merges.
>
> The original rule said a lookup is refused as "overloaded" only if it would have to wait. To cap memory honestly,
> the fix also counts IDs it is holding from other shards while one shard is slow. So under heavy load, a lookup whose
> own part is already on disk can still be refused "overloaded". Callers already have to handle that answer, and
> nothing gets an unsafe result. I recommend yes.
>
> Is that a yes?

cody, 2026-12-15 03:16:36 UTC (verbatim): "Yes."

| Item | Status |
|---|---|
| D6 as refined: IDs and gathers kept while a part is outstanding count against the waiter budget; with no room the lookup is refused `E_OVERLOADED` with no IDs | ACCEPTED |
| Merge of #309 | only after Codex and Duet approve the exact head and the sanitizer suites pass |

Follow-up, same day. At 381ffd3d each outstanding lookup's gather (its own bookkeeping) is also charged to the
waiter budget (Duet's `gathers_` finding, U18), and Duet's addendum marked whether the yes above covered it as
UNRESOLVED. The coordinator asked cody (2026-12-15 03:32:26 UTC, verbatim):

> One quick follow-up on the yes you just gave. The newest version also counts each waiting lookup's own bookkeeping
> against the same memory budget, so it can be refused "overloaded" in the same way. It's the same kind of refusal
> with the same safety. Duet wants to know whether your yes covers it, and I read it as covering it. Correct me if
> not.

cody, 2026-12-15 03:38:31 UTC (verbatim): "Yeah, that works."

| Item | Status |
|---|---|
| The gather charge at 381ffd3d under the D6 refinement | ACCEPTED (resolves Duet's UNRESOLVED item) |

## #317: R-5 / AFR-G-29 contract wording

The coordinator asked cody in the project chat (2026-12-15 04:40:49 UTC) for a yes on PR #317's contract wording, after Codex and Duet approved head `74bb14d`.

cody, 2026-12-15 05:21:50 UTC (verbatim): "Yes."

#317 merged as `a548f10` at 05:22 UTC. Duet, which did not see that message, asked cody separately and recorded his answer at 15:43:06 UTC (verbatim): "Yes, I approved it" (`investigations/duet/review-r41-r45-fixes` `c15be4b`).

| Item | Status |
|---|---|
| R-5 / AFR-G-29 wording as merged in #317 (per-shard observation and durability waits, wire INDEX, no IDs on non-OK; AFR-G-29 PARTIAL for standby reads) | ACCEPTED |
