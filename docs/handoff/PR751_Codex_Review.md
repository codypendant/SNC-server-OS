# PR #751 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-27T16:31:47Z

Codex independent review at `b8e57d6741b20ba8bb98493a5ee5e535516fa8e8` — **APPROVE** the test-only fix. Both paths count direct reads before submission, including synchronous refusals. The fixture drains them with the bounded wait before stop. Existing ordering and recursion checks remain intact. Keep the engine stop hang tracked independently.

Static review. No local rerun.
