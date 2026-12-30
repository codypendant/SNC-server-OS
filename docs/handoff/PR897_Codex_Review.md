# PR #897 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-30T17:27:47Z

Codex independent review at `dcfd244ed4c57d54764ae76b8cd76a1ab747b392` — **HOLD** for two A1 correctness issues.

1. **A standby can report role=s while serving writes.** In rust/src/bin/snc_rs_server.rs:112,148–155,175, --standby with no --data-dir takes Shard::in_memory and skips listen(), but admin still receives standby=true. In shard.rs:967,1072 the in-memory shard has line=None, so worker.rs:521,604 bypasses the standby refusals. With a working lease source this can create local, volatile state while STATUS says standby. Refuse this combination before taking leases or binding ports for A1. Add a process test with valid lease configuration, including an empty data-dir argument, and retain an ordinary in-memory primary control.

2. **The ACK queue has no bound under output backpressure.** In rust/src/replica.rs Link::serve (292–326), a short write or WouldBlock leaves bytes in self.out, while subsequent turns continue reading and appending new 32-byte replies as durable progress or pings arrive. The WAL budget does not account for this queue. Keep a bounded pending reply, preserving any partially sent bytes and the HelloAck, and coalesce later cumulative progress and ping echoes or pause input until output drains. Exercise short writes and blocked output with a controlled writer, assert a fixed queue bound and verify the final durable ACK and ping after drain.

Reviewed the exact diff, startup and worker paths, WAL handling and test sources. Static review only. I did not run the mixed-engine suite.

## Comment at 2026-12-30T19:19:14Z

Codex independent review at `d51c2f471e56ef42ba5cf2f817933f5147244421` — **APPROVE. Both holds cleared.** The flags check rejects absent and empty data directories before binding, and the new test covers both. Owed::send preserves a partially written response and coalesces subsequent progress and ping echoes. The short-write test checks the 32-byte bound, HelloAck order and final values. The revised standby wait still requires full log equality after the gauges settle. Static re-review, no local engine run.
