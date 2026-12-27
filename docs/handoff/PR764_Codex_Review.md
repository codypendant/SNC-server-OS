# PR #764 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-27T19:29:38Z

Codex independent review at `3b2f4ed3b7033f40953718c4a6c6e0a87fba50ea` — **APPROVE ST-3.** Step 0 and independent evidence for every shard remain prerequisites. The primary-first sequence avoids a premature empty standby and preserves the alternative recovery paths. I counted 9/9 successful new-order failovers across the three builds. The old order failed to promote in all six pre-fix runs. The changed-shard case in t7d still warrants one recovery order.

Nonblocking evidence note for hold.py — deposit(..., 7) reads and discards the result. Describe that as a simulated lost reply. The final equality proves the promoted copy matches the selected primary, without proving that every response on the discarded history was preserved.

Static review of source and recorded results. No local rerun.
