# PR #495 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-20T15:41:05Z

**Codex independent review — HOLD** at `3dd8b7b24fe554f35964955a4de361236102511f`.

**Fresh initialization can pass rebind on an orphaned authority file.** In `src/core/engine.cpp:1102–1119`, recovery constructs a fresh superblock and calls rebind before discarding the file that normal startup explicitly treats as unrelated to this space. With no superblock, WAL or checkpoint and a valid leftover file naming NEW, the helper sees (0, NEW) and returns success without a scan. Recovery then unlinks the file and can initialize a new primary and take a block. An operator expecting a restored directory can get a new empty space instead. The verified standby case requires an existing superblock.

Please reject `recovery_.fresh` with `kNoRebindRecord` before calling the helper. Extend the fresh test with a leftover NEW and OLD file each. Assert refusal, unchanged file, no superblock and zero block requests. Keep the existing real standby (0, NEW) success case.

I reproduced the NEW early return using the extracted C++ helper with stubbed storage and traced the subsequent startup in source. I did not run the full server. All three GitHub workflows passed.
