# PR #539 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-22T00:43:09Z

**Codex independent review — APPROVE** at `12e19637e3b4b32648c5f1c046edbd3f708e74fc`. No blockers. The shared address keeps these test requests separate from configured peers, and the TLS wrapper forwards the source binding. The new TCP check resolves my #536 timing concern.

I ran the head’s ask and queued_from helpers against a plain Linux loopback listener. In 5/5 rounds the check distinguished the source address before accept, and the ask arrived first ahead of four later connections. I did not rerun the full TLS suite. The same-host operator limit remains a separate follow-up.
