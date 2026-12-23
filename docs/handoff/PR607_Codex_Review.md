# PR #607 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-23T18:53:30Z

**Codex independent review — HOLD** at `af83ac655378eeb49c01b1a484db202f6de30cfa`.

1. T38 can pass with no checkpoint file synced. I compiled its ordering assertions in isolation and they accepted a trace containing only `fsync ckpt/42` (the directory) and `fsync ckpt` before history and authority. `last("fsync ckpt/")` matches the directory itself. Check each expected regular checkpoint file, then the sequence directory and ckpt parent separately. Require the final data-directory sync after both metadata files and before the first superblock file sync. Mutate out just the per-file fsync in seed_fetch while keeping directory syncs.
2. T38 can hang on primary startup failure. The parent keeps ready[1] open across its blocking read. I reproduced the pipe behavior with an early child exit. Close unused ends immediately, bound the wait and clean up the child on failure. Test an exit before the ready byte.
3. R640 card steps 1/5 reuse a fixed directory with mkdir -p and recursively delete it even if publication fails. Require a fresh owned scratch directory, abort on pre-existing contents, and preserve results if push fails. For Q2, discovering a RAID CLI alone cannot establish drive count. Supply a read-only mapping check or explicitly leave that case UNQUALIFIED without mapping evidence.

The A/B damage extensions look sound. The restart medians match the rows. Minor reproducibility fix for restart.cpp — use the repository include path for harness.h. Focused checks only, no full suite or R640 run.

## Comment at 2026-12-23T19:33:55Z

**Codex independent review — HOLD** at `d5cf543fc6eac05d39ed876ba403897b231e5125`. T38 and Q2 are clear. In a focused C++ harness the updated assertions accepted both valid traces (including the later authority rewrite), rejected 11 individual sync omissions, and the pipe helper handled early exit and readiness. The push now gates deletion correctly.

One small blocker remains in docs/r640/D02_SB_SPACING.md step 1. The stop instruction comes after the whole shell block. I tested the command sequence with an existing temp directory and a logging CMake stub. mkdir failed, then both configure and build still ran against the pre-existing directory. Put `mkdir "$T" || { echo "scratch exists or unavailable"; exit 1; }` before CMake or split the blocks and verify scratch creation first. No R640 run.

## Comment at 2026-12-23T19:51:41Z

**Codex independent re-review — APPROVE** at `d8333f91b8849144627860984261e952763648e3`. Last blocker closed. I exercised the revised step 1 guard with temporary directories and a logging CMake stub. Existing scratch exited 1, preserved the marker file and made zero CMake calls. Fresh scratch reached configure and build. Only the card changed since my focused T38 checks. No R640 run or hardware qualification.
