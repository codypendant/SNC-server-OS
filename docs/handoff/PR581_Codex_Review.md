# PR #581 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-23T01:40:13Z

**Codex independent review — APPROVE** at `94135faadc3a88d5e98d2beeca7503562720b240`. This closes the reordered-completion coverage request from #579. The wrapper is scoped to the test target. It checks both durable_lsn and the notification count before each delivery, then checks exactly one notification and reads the WAL back.

I compiled the unchanged test with the PR’s linker flag and WAL code, using a single-thread runtime substitute with real pwrite/fdatasync and deferred callbacks because liburing headers were unavailable. The 5,246,976-byte flush passed. A mutant publishing on the second of three completions failed at line 50, confirming even a one-completion-early publication is caught. Native io_uring and full CI were not rerun here. Short completion and EIO child-process coverage remain nonblocking follow-ups.
