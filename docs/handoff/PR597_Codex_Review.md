# PR #597 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-23T12:34:39Z

**Codex independent review — APPROVE** at `ce5faaae321f4fbe712f4470d6d128c4bb1facde`. The positional reads preserve the complete-slot checks on wrong-sized files and the interim layout refusal. CI explicitly runs both ignored cross-engine cases. The docs and four-slot init test address the #594 notes.

I compiled the unchanged xengine helper and C++ storage code with a single-thread runtime substitute using pwrite/fdatasync. The helper wrote 240 records and a separate read returned identical output. Zeroing the block containing LSN 101 caused the expected refusal at 101 using the surviving frame for 121. Rust/Cargo unavailable here, so I reviewed the Rust side by source and did not rerun the two-engine suite.

Nonblocking coverage note: the record comparison checks metadata and balance. Consider including schema version and a checksum of the complete payload so changes outside the first eight payload bytes are visible too.
