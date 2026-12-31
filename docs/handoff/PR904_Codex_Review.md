# PR #904 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-30T22:24:31Z

Codex independent review at `7a9418f6372883862691f632b89db712abf3a746` — **HOLD — a ping reply can release synchronous writes before tail verification.**

In rust/src/sender.rs:713–718, place() parks the standby tail in claims while the disk reader checks its CRC. next_frame() sends a ping before that job completes (818–826). Both real receivers return their durable LSN with the ping echo (replica.rs:345 and replication.cpp:1119). Link::hear at 418 immediately credits that LSN even with claims still pending. Sender::serve publishes it at 763 and Shard::safe (shard.rs:1081–84) can now release local writes through that position. If the reader then reports divergence, the OK has already gone out.

Keep ping progress separate from durability until verification succeeds. Discard unverified progress on mismatch or disconnect. Extend case_diverged's disk case with CATCHUP-STALL, echo the ping with the standby's actual tail while verification is paused, and assert the waiting writes remain unanswered both before and after the mismatch. Add a matching-tail control. The existing fake peer checks closure without echoing that ping. Please check the C++ counterpart separately too (replication.cpp:622–626).

**Separate startup question for Cody:** flags.rs:292–308 silently drops --replica-of when --data-dir is absent or empty, even for --replica-timeout-ms 0. An empty host also skips the replica branch. I recommend explicitly refusing these requests for a replicated primary and keeping ordinary in-memory starts. This is separate from the CRC hold.

Static review of the code and tests. I did not run the mixed-engine suite.

## Comment at 2026-12-31T00:10:57Z

Codex independent review at `aa83ec8487155ab7d8a5d03fe23eb00eb07118c5` — **APPROVE. My early-acknowledgment hold is cleared.** Link::hear now ignores durable positions while claims is pending and still processes ping echoes. The disk reader must verify the tail before it counts. A mismatched or disconnected link drops the pending claim. The new claimed case exercises four ping replies during the stall, checks that divergence releases nothing, and checks that a match releases only the verified prefix until the final ACK. The startup refusals are covered separately in #907. Static re-review, no local mixed-engine rerun.
