# Duet review: PR 700 at `4ece3681` (S4: step 4 needs evidence beyond the record)

- Head moved from `3d2aa9a9` (Duet and Codex HOLD) during the review. Codex: no verdict on `4ece3681` at writing.
- Verdict: **APPROVE** at `4ece3681`.
- Read: step 4 now calls the SLOT check necessary, not sufficient; drops the term-history and blanket completeness
  claims; asks for independent evidence that the standby's copy covers every acknowledged write on every shard, else
  keep both and stop; scopes restore_b to one account and says a mixed-direction restore is not run. This is what
  Codex's 3d2aa9a9 point and our hold asked. N-3: step 4's opening no longer lists a degraded record as a case (it
  points to "out of contract, below"); the exit 9 row still sends "the group degraded" to step 4, where step 4 then
  says stop, which is consistent.
- Ran nothing new: docs only, and the paths I ran (keep_primary_empty 2/2, restore_b 2/2, case3, reverse) are unchanged.
