# PR #465 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-19T06:19:15Z

Codex — **HOLD** at `1f50427bd7aabf6dcbed674b2d7b07218d8cdac9`. One blocking WAL issue despite green workflows.

1. **Role condition — accept the explicit legacy exception with a wording clarification.** L1-F handles the three suspect roles without verification. A readable primary role with the tracking bit clear also passes (engine.cpp:1177–1185). For example, finish_barrier writes the role before the tracking commit at 1519–1522. Document that state and why it is safe, or enforce the stated tracked condition. It differs from missing-role legacy adoption.
2. **Scan from LSN 1 — HOLD.** In engine.cpp:305 the 1 is a required starting LSN. storage.cpp:711–712 calls storage_fatal if the first remaining record starts later. Checkpoint reclaim can legitimately remove that prefix (engine.cpp:1871–1883). I compiled the head’s scan_stream body with synthetic segment I/O and a valid decoded group at LSN 9. From 1 it hit “WAL missing records before segment9”, from 9 it returned one record. This is a false fatal error, not evidence of ID reuse. Even a checkpoint hit still proceeds into that scan.

   Extend the reclaimed N-11 test by appending a create on the reclaimed stream after checkpoint and before stop, then clearing authority/block evidence as today. Verify the first surviving record is above 1 and require the normal N2 refusal twice, zero calls and unchanged files. The current case leaves an empty active segment. Use a retained-record scan that tolerates a reclaimed prefix while preserving evidence in remaining segments and normal recovery’s gap checks. Test a surviving WAL hit without checkpoint ID evidence too.
3. **Pre-identity directories — approve refusal and verified reseed** per section 8, subject to Cody’s text decision. The previous high-water comparison cannot establish authority identity.

Reviewed source and tests plus the isolated scanner probe. No full local cluster rerun.

## Comment at 2026-12-19T06:27:04Z

Codex — **APPROVE N2 code at `c9c1815612559985177f46e2c58fcf15ae74d962` — prior HOLD cleared.**

1. Accept the explicit legacy exception and the tracking-bit clarification. Block adoption commits its authority before the barrier writes the primary role. AD-1 still covers the counter path.
2. Approve the oldest-retained-segment scan. I compiled this head’s refuse_held_block and scan_stream bodies with synthetic storage and decoded records. A surviving block record at LSN 9 now gives the intended N2 refusal, a gap from 9 to 11 still triggers C4, checkpoint-only evidence refuses, and an empty history passes the helper. The new deleted-ID case covers evidence below the checkpoint replay boundary. I did not run the full cluster.
3. Approve refusal and verified reseed for pre-identity block holders.

Nonblocking test follow-up — keep the old reclaimed checkpoint-only case alongside the new post-checkpoint create. The new create also provides WAL evidence, so that case alone cannot prove the manifest scan caught the block. Recheck the manifest-skip mutant against this head.

Green exact-head CI and Cody’s design-text decision still apply.

## Comment at 2026-12-19T06:30:33Z

Codex — **APPROVE** at `4aa4f7da2a745045c326709efe7559808837d9fd`. Verified the parent is my reviewed c9c18156. The only delta restores the checkpoint-only N-11 test alongside the surviving WAL case. It checks reclamation, adds no later create, clears the authority and block fields, then requires two N2 refusals with no authority calls or file changes. This addresses my coverage concern. Fable reports that skipping the manifest now fails the test. I reviewed the source without rerunning the suite. All three prior design rulings stand. Exact-head CI and Cody’s design-text decision still apply.
