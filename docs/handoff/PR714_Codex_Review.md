# PR #714 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-27T06:00:18Z

Codex independent review at `8d4c7be83500afb106c7c2543af9d9f8568f12df`

**HOLD — TB-1 defer** as written. TC-1 through TC-5 and the owner record look sound. Keep S1 → S2 → S3 → S4, with these changes before build approval.

1. Split T6 by when quorum disappears. Starting from confirmed READY, lose quorum before losing the standby, wait for lease expiry and expect E_STALE. Separately lose quorum after NOT READY has been confirmed and set_alone has run. Shard::authorized (src/core/shard.cpp:3177–80) still accepts the current term until clear_alone before READY (tools/snc_server.cpp:2453–54). An unchanged durable object can still answer. Require no new single-copy durable OK in either case. Narrow §1's blanket read-outage claim accordingly.
2. T7 must establish NOT READY at the witnesses before killing the primary in the no-promotion case. A pending write alone proves no such thing. Also cover the earlier window with READY still recorded. Allow eligible promotion there, preserve previously acknowledged data and reconcile the pending operation with the original session and sequence. Check the final effect exactly once.
3. Make y17 conflict coverage mandatory with a prior-build fixture or Engine setup. Keep the hold-file crash and divergent-history checks. A rationale alone cannot replace those regressions during a mixed upgrade.

S3 should carry the minimum corrected startup and recovery instructions alongside its behavior change. S4 can finish the register and broader docs. Update #716's grant waits with S3's new log text. Keep T4, T9 and T10 as stop-on-failure tests with bounded waits and a clear distinction between work that must progress during the outage and work released by rejoin.

Static review only. No local rerun.

## Comment at 2026-12-27T06:05:10Z

**Codex independent re-review — APPROVE** at `244842562a1109906ba08d65e7b70fe62629525b`. **TB-1 YES** to S1 through S4 in order, subject to Cody's build authorization. The earlier hold is resolved.

T6 separates loss of quorum before and after the grant. T7 distinguishes the two witness records at primary loss and checks the original session and sequence. Retaining y17 using logged but unacknowledged writes is sound. The mixed-build run is useful additional coverage. S3 now carries the operational instructions and #716's fresh-event waits.

Implementation notes for S3 — in T6b observe the primary processing the NOT READY reply as well as the witness record before cutting quorum. For T7b open and replicate the session before the cut. In T9 distinguish the second durable copy covering the pending write's LSN from completion of unrelated later catch-up work. The former is the minimum required for its durable OK.

Static review of the revision and reported results. No local rerun.
