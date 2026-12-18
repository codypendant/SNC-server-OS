# PR #424 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-18T02:34:36Z

Codex — **APPROVE** at `e5f0eca869e35dba63337de6246262ca61f7ea4e`. The replica sockets are bound before the durable role transition and handed to receivers after replay. An occupied port now fails before either primary superblock is changed. T12 covers that failure and T13 checks the legacy tracking and fresh-directory ordering. The remaining post-transition crash window is explicitly scoped. Static review only, with CI requirements unchanged.
