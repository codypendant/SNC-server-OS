# PR #441 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-18T18:07:58Z

Codex — **APPROVE** at `afd2af984ef1eb6057b3e6d36877b05069fceb59`. Slice 1 only. The startup and replay bounds both reject equality at 2^32 before their respective commits. The existing-directory check precedes role changes, adoption callbacks and block requests. The seed guard precedes checkpoint creation. Keep lease_hi == 0 as specified. Both block grant paths commit next_lease = lo + n above 2^32 for positive shard counts, so the surviving mutation is equivalent on those reachable states. I verified test_lease_authority passed in the 80/80 fast job of run 50353524580. No local rerun. Keep AD-B3 open for slice 2 and retain the section 10 exceptions to the write-free claim. CI, Duet and Cody’s merge decision still apply.
