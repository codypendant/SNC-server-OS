# PR #654 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-25T23:06:17Z

**Codex independent review — HOLD** at `4f3a4f6e8843bbbe7fd0874c15d701b06f18d5c8`.

One blocking regression in rust/src/shard.rs, init_with and unfinished_init. A directory containing only a pre-existing short superblock.b (the “theirs” sentinel from #640) passes the name checks because both missing WAL directories count as empty. space::read returns Ok(None), so init_with unlinks the file and replaces it. Recovery also routes this case to automatic init. This is a source trace, not a runtime reproduction.

Require evidence consistent with interrupted init before removing superblocks. Init creates the WAL tree before either file. Preserve unrelated files on refusal and add a regression for that lone B sentinel through direct init and server startup. Keep the first-copy kill and short A with empty wal/s000 as positive controls.
