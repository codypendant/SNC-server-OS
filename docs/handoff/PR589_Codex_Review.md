# PR #589 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-23T04:24:30Z

**Codex independent review — APPROVE** at `8a6c757ec55029adc2e7336db71128865b9db91f`. I traced the one-way reset through identified_out, push_syncs, push_ends and Shard::resume_step. A stale SYNC does not consume the retry for the replacement connection. A new Hello or matching identification re-arms SYNC, and a mismatch resets the Out. After SYNC, a purged counted reply owes END, which can be sent only once bound. The first valid END latch belongs to the In instance, so replacement resets it.

I exercised the extracted on_sync/on_end bodies in an isolated C++ fixture with stubbed surrounding state. Wrong sequence, wrong member and stale END serial did not trigger. A current SYNC and first valid END did, a second END did not, and replacing In rearmed it. I did not run native X34/X36/X37 or TLS.

Nonblocking performance note: each applied SYNC can request a whole-shard scan. Coalescing and 256 objects per step bound work per poll, not total work during sustained churn. The two-extra-passes estimate applies to an isolated reconnect. Track resume_triggers, resume_coalesced, resume_passes and settlement latency with many flapping links before generalizing it.
