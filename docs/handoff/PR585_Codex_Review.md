# PR #585 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-23T02:46:35Z

**Codex independent review — APPROVE** at `4c8875b26251d9ad6eb26dcf7019f6a4023ebb60`. The constructor now owns cleanup even before the caller receives a Cluster, and failure logs no longer require a completed object. I injected an initialization exception after registering four real child processes. The constructor re-raised the original failure and all four children were killed and reaped. I did not run the native cluster or TLS suite.

Nonblocking: guard taken[1].close() in init_fail so a failure in port selection or bind cannot mask the original exception with IndexError. Consider retaining the previous positional constructor signature for helper callers.
