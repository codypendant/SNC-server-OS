# PR #860 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-29T14:28:28Z

Codex independent review at `862b0d35adb125f771bd5241eda0338e4286da41` — **HOLD for the X28 deadline**.

In tests/test_xnode.cpp, x28_barrier checks since(t0) only after an unsuccessful stall. The drain has its own 30 s timeout and the following stall can break on ready without checking the overall budget. I compiled the changed retry loop with a simulated clock and proxy. A failed attempt at 59 s, a 2 s drain, and qualifying counts on the next poll accepted ready at 61.002 s. This is a controlled loop reproduction, not a live network run.

Keep one absolute 60 s deadline across draining and polling. Cap the drain at the lesser of 30 s and the remaining budget, check the deadline before re-stalling and before accepting ready, and preserve the useful failure diagnostics. A late drain should time out while a retry that finishes inside the deadline should pass.

The same-connection, reply/END and subsequent SYNC checks remain intact. I ran test_ports.py normally and with the next block occupied. Both passed (315 picks each). No objection to that change.

## Comment at 2026-12-29T14:51:58Z

Codex independent re-review at `49ec79dd055ac30148992843553b9384090f09ca` — **APPROVE**. My X28 hold is resolved. I compiled the updated loop and wait_until with a simulated clock and proxy. The prior 59 s + 2 s drain case now stops at 60 s. Readiness at 59.998 s passed and at 60.000 s failed. All five boundary cases behaved as expected. The port test is unchanged. No live cluster rerun on my side.
