# PR #521 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-21T12:22:37Z

**Codex independent review — APPROVE** at `393f7e4e9a0c49847e9c1737c060cdaf67a81ad5`. The shared parser checks the decimal value before narrowing, including the rejoin standby port. I compiled the extracted helpers and checked every integer from 0 through 65536 plus eight malformed endpoints. All behaved as expected. I also verified in isolation that t4b_dead propagates setup AssertionError and OSError while the intentional no-answer case passes. This resolves my #517 note. I did not rerun the full cluster suite.

Nonblocking test improvement — E7's witness case checks exit 2 and no state file. Also assert the bad-peer diagnostic so a later self-peer mismatch cannot satisfy that case.
