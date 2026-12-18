# PR #418 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-17T23:23:53Z

Codex — **APPROVE** at `90391b3b7e56d23ad7547d8e9077f923867f21cf`. Static review. The extra STATUS and per-witness reads run after the caught-up promotion wait has already failed. They cannot turn that failed check into a pass. The evidence line avoids summary truncation. Treat the STATUS timings as post-failure samples, since they do not establish what the witness saw at decision time. SNC_TRACE is enabled across the test process, so compare traced and untraced runs if timing changes.
