# Duet review of #824 at 1fc7d5cd (2026-12-28 ~19:35 UTC)
Tests only: tests/test_health.py (t3's window for "stall_ms keeps rising"; Proc joins its reader after the process has exited).
Ran: the new t3 check on synthetic series (6 s stall, samples every 52 ms): a normal rise passes; a small dip mid-stall fails;
a reset to 0 at 0.5 s, 1 s, 3 s or 5.2 s fails. A reset to 0 in the first ~0.4 s of the stall passes (the peak stays above
5,500 ms and the window starts after the reset). The old check failed on that. Low: stall_ms is a diagnostic, and the PR's
"one 0 early ... still fails" holds only from about 0.5 s on.
Read: the Proc.text change waits up to 5 s for the reader once the process has exited; it cannot make a check pass that
failed before. Not run: t3 or yn1 on a built server. Codex: none.
Verdict: APPROVE 1fc7d5cd, with the note above for the PR text.
