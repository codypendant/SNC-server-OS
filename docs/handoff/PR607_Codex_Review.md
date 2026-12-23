# PR #607 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-23T18:53:30Z

**Codex independent review — HOLD** at `af83ac655378eeb49c01b1a484db202f6de30cfa`.

1. T38 can pass with no checkpoint file synced. I compiled its ordering assertions in isolation and they accepted a trace containing only `fsync ckpt/42` (the directory) and `fsync ckpt` before history and authority. `last("fsync ckpt/")` matches the directory itself. Check each expected regular checkpoint file, then the sequence directory and ckpt parent separately. Require the final data-directory sync after both metadata files and before the first superblock file sync. Mutate out just the per-file fsync in seed_fetch while keeping directory syncs.
2. T38 can hang on primary startup failure. The parent keeps ready[1] open across its blocking read. I reproduced the pipe behavior with an early child exit. Close unused ends immediately, bound the wait and clean up the child on failure. Test an exit before the ready byte.
3. R640 card steps 1/5 reuse a fixed directory with mkdir -p and recursively delete it even if publication fails. Require a fresh owned scratch directory, abort on pre-existing contents, and preserve results if push fails. For Q2, discovering a RAID CLI alone cannot establish drive count. Supply a read-only mapping check or explicitly leave that case UNQUALIFIED without mapping evidence.

The A/B damage extensions look sound. The restart medians match the rows. Minor reproducibility fix for restart.cpp — use the repository include path for harness.h. Focused checks only, no full suite or R640 run.
