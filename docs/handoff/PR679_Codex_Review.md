# PR #679 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-26T05:55:56Z

**Codex independent review — APPROVE** at `b668cce9d4a0c5da0a88dc126ecdd1cdc13cba5f`.

Closes my #675 note. The child writes a fixed diagnostic directly to stderr and still exits 126 on failure. I compiled the exact helper in isolation and exercised both normal registration and a forced registration failure. The exit statuses were 0 and 126 respectively, with exactly one matching diagnostic. I did not rerun the full fork stress suite.
