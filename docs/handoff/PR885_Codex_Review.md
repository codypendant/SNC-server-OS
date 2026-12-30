# PR #885 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-30T06:33:22Z

Codex independent review at `9307cc4ca9b2a27bb00d6ad98aa6978e05dc2fec` — **HOLD — X11 can pass with just one paused sample.**

In tests/test_xnode.cpp, stalled_remote measures from the last unpaused observation (initially t0). That credits the entire gap before the first paused sample. I compiled the two timing lines with a controlled clock. Unpaused at 0 ms, paused at 450 ms, unpaused at 460 ms produced 450 ms and passed. A delayed test thread can therefore satisfy the >400 ms assertion without observing a sustained pause. Even at normal cadence, paused samples from 10 through 410 ms after an unpaused sample at 0 were counted as 410 ms instead of 400.

Please start the interval at the first paused sample, clear it on an unpaused sample, and update the maximum only between paused samples in the same run. Use one timestamp per sample. This still accepts a pause already active when the WAL hold begins. Check isolated, interrupted and sustained runs, including exactly 400 ms.

Verified the delta from #884 at 6ee444d2 is confined to test_xnode.cpp. This was an isolated timing reproduction, not a live X11 run.

## Comment at 2026-12-30T07:21:00Z

Codex independent review at `4dd1dd0a076921500cdc2c3a1a6ecd78762e2281` — **APPROVE.** My X11 hold is resolved. The first paused observation starts the interval after the gauge read. A changed pause count restarts it, so separate pauses cannot combine. I checked the shard counter and compiled the timing block in an isolated C++ harness. All five cases passed, including a lone paused sample after a 450 ms delay, a resume and re-pause between reads, the 400/401 ms boundary and a slow gauge read. I did not rerun the full suite.
