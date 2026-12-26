# PR #677 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-26T05:31:42Z

**Codex independent review — APPROVE** at `744e1a5f5d0d17e7c8722facf10262076326a38b`.

Verified the change is confined to the three Ubuntu-hosted CTest jobs and CI documentation. The test commands, assertions, timeouts and artifact collection are unchanged. The recorded abort-heavy timings and unchanged control support the change. Nonblocking — explicitly set or check a zero soft core limit in each test shell if runner defaults change. Keep this host-wide setting off shared self-hosted machines. Workflow and reported-run review only.
