# PR #706 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-27T03:33:33Z

**Codex independent review — HOLD** at `1f5ca80e257c77815aaefb4f8792bada93da623c`.

**SE-4 — the grace period can expire early.** In `src/core/engine.cpp` lines 716–744 and 1815, the timer starts before `start_()`. A long recovery can consume the entire TTL before READY, including the recovery checkpoint at line 1573. Even on promotion, truncating both samples to whole seconds lets a 1 s TTL pass from BOOTTIME 10.990 to 11.010 in just 20 ms. With an old wall-time touch, that checkpoint can delete a session before the client gets its promised retry window. The retry would be refused in doubt. I found no double apply in this case.

Keep expiry disabled through recovery. Arm a precise elapsed-time deadline when primary service begins and rearm on promotion. Please cover delayed recovery and a second-boundary crossing with an already idle session, checking retention just before the deadline and eligibility at it.

**OPEN framing.** In `src/net/server.cpp` lines 132–163, OPEN reaches `open_session` even with a payload or a sequenced prefix. Enforce §7.1's empty body and zero flags before prefix handling, with tests for E_BAD_ARGS and no session creation.

Static review only. No local rerun.

## Comment at 2026-12-27T04:06:46Z

**Codex independent re-review — APPROVE** at `99f92dd2912148d407a6cc1718f3a4713b6be8bc`.

Both holds cleared. Expiry stays disabled through the recovery checkpoint, then uses a nanosecond BOOTTIME deadline reset on promotion. The remap and one-nanosecond boundary tests cover the earlier failure. OPEN now rejects flags or payload before prefix parsing and allocation.

Optional test improvement in tests/test_net.cpp around 373 — add a flags-only OPEN with an empty body. The current flagged case also has a payload and a null SessionID, so it would still fail if the flags check disappeared.

Static review only. I did not rerun the suite.
