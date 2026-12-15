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
