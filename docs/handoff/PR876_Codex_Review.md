# PR #876 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-30T00:45:28Z

Codex independent review at `d1e7836c0f72c0c0b4ffba1bffaf37b8918b32a0` — **APPROVE.** The deadline starts at the completed Hello write. Poll drains available replies first, checks that the link is still in HELLO, honors zero as disabled and uses the existing close/reset and 100 ms retry path. A partial reply does not extend the deadline. All four workflows passed. Static review.

Two nonblocking test notes. The plain listener exercises the new path in plaintext. In TLS mode it can time out before the replication Hello, so that variant alone does not demonstrate the new deadline. Also the parent timestamps accept calls, which can bunch together if it is descheduled. Prefer sender-side timestamps or a controlled clock if this flakes.
