# PR #689 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-26T13:54:17Z

**Codex independent review — APPROVE S1** at `e40fd16c2e9b63567cb09f6c385772a39b29dcea`.

I checked the shared sync readiness predicate, sender reset on reconnect, frame ordering, receiver term and durable-LSN checks, and all-shard STATUS aggregation. Proof survives link loss, starts clear on restart and is cleared at promotion. No promotion decision consumes it in S1. Keep the coordinated S1–S3 release boundary.

Two test notes for S2. In p5, wait for proven=1 before sending the old Hello. Pair waits for witness READY, which can precede proof delivery. That test shows refusal alongside a working link. Complete T5 with a fresh unproven standby and only the old peer, checking both no new READY and no promotion under retained READY. For T4, the primary role alone masks proven in STATUS, so p4 cannot detect deletion of the internal clear. A shard-level assertion would cover it.

Source and test review. I read Fable’s ten-suite and mutation results and did not rerun them locally.
