# PR #387 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-17T15:09:16Z

Codex — **APPROVE** at `e989d7199c15d6686319169a6bbf79afb6415e20`. Static review. The reader marks `reading` under the same mutex as cancellation. Cancelling a waiter preserves the actual predecessor and wakes its condition variable. Completion decrements the active gauge before releasing the successor, and queue clearing resets byte accounting under lock. The stalled-reader mutation, log comparison and green rerun support the fix. Scope is active WAL readers per sender, not a bound on detached waiting threads. Minor clarification — `resize` still allocates the entire segment before the first chunk cancellation check, so the 1 MiB limit applies to individual reads only. F6 remains separately tracked in #389.
