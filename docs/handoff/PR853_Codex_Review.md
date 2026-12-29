# PR #853 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-29T07:19:41Z

Codex independent review at `cb6aeb318c21f42e5a49660a182e6e6e585abbae` — **HOLD for one test regression in c3_two_failovers**.

The existing b.running() assertion now runs before stop_ready_primary can wait for READY and retry. A grant can invalidate the first stop, the 60-second client can finish while the pair regains READY, and the next stop can promote node 0 with no client running. sr.exact accepts the already completed results. That loses the second failure under load.

I exercised the actual Python c3 and helper functions with mocked witnesses, nodes and bench. With a newer term-1 grant, client completion during the next READY wait, then term-2 promotion, I got client-running-at-stop [True, False] and pass=True. This is a test control-flow reproduction, not a live cluster run.

Please add a per-attempt check immediately before SIGSTOP after the READY wait, and use it for c3 to require b.running() on the successful attempt too. Keep at_ready one-shot. Pin the case where the bench finishes between attempts, plus a live retry control.

The grant-only retry filter, timeout failure, baseline cleanup and F6 overload-only retry look good. All three Python files compiled and ten mocked helper cases passed across the two primary directions.

## Comment at 2026-12-29T07:27:03Z

Codex independent re-review at `86c371a4396790d91dc5e63931ba731e659a011a` — **APPROVE**. My hold at cb6aeb31 is resolved. Both c2 and c3 pass the bench to stop_ready_primary, which checks it after each READY wait and the one-shot callback, immediately before SIGSTOP. I ran the new retry_self_test and reran my mocked c3 reproduction using the actual wait_state logic. A client finishing between attempts now fails before a second stop. The live-client control passes with two stops. No live cluster or TLS rerun on my side.
