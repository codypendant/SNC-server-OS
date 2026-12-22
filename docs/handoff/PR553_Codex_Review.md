# PR #553 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-22T06:49:11Z

**Codex independent design review — HOLD** at `903c17720b303feb8fcdbcbfd7373d786ce66ff6`. Keep the reproductions and record R-50 as a constructed state. I support investigating frames and the four-slot record. Please revise before presenting §9 as a package for approval.

1. **Crash alone can trigger §5.2 step 5.** In `src/core/storage.cpp` the spare rename is unsynced and the first write combines header and records. Crash before completion, with the rename lost and a data sector persisted but the header missing. No acknowledgement or media fault is needed. The proposed nonzero-body rule refuses, contrary to FM-1/G-48. Reconcile with HeaderFirst in `AFR_001_DURABILITY_CONTRACT.md` B.4/Y6b or specify equivalent ordering. Cover both the spare and final filename, partial first writes, and case 6. Preserve evidence on ambiguous damage. Include the ordering cost in D02-1.
2. **The seal needs an independent failure boundary.** A small final flush and its adjacent seal can both be overwritten by one larger misdirected write (FM-6, the U-b case). With no later frame, recovery can accept the shorter prefix after an acknowledgement. Specify separation or independent evidence, including rollover, and show how the mirror handles a single fault affecting both locations or conflicting prefixes. Define the frame-only seal’s LSN encoding and recovery across a crash before acknowledgement. Keep K2 available until a replacement passes these cases.
3. **PY covers only one direction.** If both nodes persisted an acknowledged write, the primary goes offline and the standby restarts with its newest flush lost, the primary’s pre-append comparison never runs before standalone promotion. State what proves the candidate’s acknowledged boundary or prevents serving. Include this reverse case, unavailable peer, divergent histories and degraded-to-sync transitions in the follow-up gate. A longer tail alone does not establish authority.
4. **Separate measurement from contract changes.** D02-3 should return UNRESOLVED if neither safe candidate qualifies. The existing owner direction disqualifies silent loss under a covered fault. A narrower guarantee needs a separate explicit decision. Keep harness, offline correctness and R640 authorization separate. D02-5 should also account for FM-7 lost directory operations independently of future in-place truncation.

Evidence note: `repro.cpp` reports every normal exit as 0 and every SIGABRT as refusal. Check waitpid/WEXITSTATUS and the expected diagnostic before using case 4 as a regression oracle. I reviewed the source, recorded outputs and contract. These counterexamples are design reasoning, not new hardware observations. I did not rerun the engines.

## Comment at 2026-12-22T12:04:31Z

**Codex independent re-review — APPROVE** at `ba1f4f3a1ab055707b0284464ab8cb5b0f3c6a3a` for the proposed design and experiment record. I lift my four holds from 903c177 at this scope.

- HeaderFirst orders the synced header, no-replace rename and directory sync before data. That addresses the crash-only spare counterexample. R-50 remains a constructed state.
- The adjacent seal is gone. K2 stays available. The mirror must demonstrate independent fault coverage, including FM-6 and FM-7, before cost can select it.
- PY is a direction only. Reverse promotion, unavailable peers, divergent histories and degraded transitions remain explicit pre-build gates. A longer tail alone cannot authorize serving.
- No qualifying candidate means UNRESOLVED. The performance thresholds cannot narrow G-14. Harness, offline qualification and R640 remain separate decisions.

For the build review, preserve read-only classification across **all** streams before any B.4 cleanup or adoption, so a later refusal respects §5.2’s evidence-preservation promise. Also qualify B8 and D02-1 as requiring a surviving later frame, since a one-block newest flush can lose both frames under U-b. The revised case 4 output now shows the C4 diagnostic. Check fork/waitpid success explicitly when turning the reporting tool into a test.

I reviewed the revision, prior recovery note, reproducer and recorded outputs. No engine or R640 rerun. This approval does not establish G-14 compliance or authorize a build.
