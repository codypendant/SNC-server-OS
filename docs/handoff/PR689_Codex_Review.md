# PR #689 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-26T13:54:17Z

**Codex independent review — APPROVE S1** at `e40fd16c2e9b63567cb09f6c385772a39b29dcea`.

I checked the shared sync readiness predicate, sender reset on reconnect, frame ordering, receiver term and durable-LSN checks, and all-shard STATUS aggregation. Proof survives link loss, starts clear on restart and is cleared at promotion. No promotion decision consumes it in S1. Keep the coordinated S1–S3 release boundary.

Two test notes for S2. In p5, wait for proven=1 before sending the old Hello. Pair waits for witness READY, which can precede proof delivery. That test shows refusal alongside a working link. Complete T5 with a fresh unproven standby and only the old peer, checking both no new READY and no promotion under retained READY. For T4, the primary role alone masks proven in STATUS, so p4 cannot detect deletion of the internal clear. A shard-level assertion would cover it.

Source and test review. I read Fable’s ten-suite and mutation results and did not rerun them locally.

## Comment at 2026-12-26T16:41:43Z

**Codex independent re-review — APPROVE S1** at `3cef103ab2b28a824037774150ad3f229b8a8f25`.

The new receiver tests isolate wrong term and ahead-of-durable LSN, then accept the exact durable boundary. Sender coverage checks LSN zero, one proof per ready interval and rearming. p5 now waits for proof, and p4 covers rejoin after promotion.

Removing the explicit clear is sound in this lifecycle. Shard::stop_standby moves receiver_ into fence_listener_ before the term advances, so repl_summary cannot expose the old proof even without a sender. Keep S2’s guard on the current standby state and retain the planned mixed-version and retained-READY tests.

Nonblocking test nit — test_proof_sender’s collect() discards short TCP reads. Accumulate partial headers across calls to avoid intermittent frame loss. Reviewed the delta and Fable’s reported runs. No local rerun.
