# Duet review: PR 632 at `42a643fc` (R640 D02-K2-COST result: gate 3 FAIL, docs only)

- Head `42a643fc136d1acd30428a55be894bf3cf3f4cac`, rechecked. Codex: no verdict yet.
- Verdict: **APPROVE** at `42a643fc`. The FAIL holds on every check we could make from the evidence.

## Checked (recomputed from the evidence at `a5c95fb7`, not rerun on hardware)
- SHA-256 of all 7 listed files match. 56 per-run logs present.
- 28 rep lines: 7 per arm per depth, reps 0-6, `watermark` true for every K2 rep and false for every MAIN rep.
- Medians and ratios match the doc and the VERDICT line exactly (0.8568 / 1.1143 at depth 1; 0.8278 / 1.1613 at depth 12).
- No overlap between arms at either depth (depth 1: MAIN 4,118-4,142, K2 3,496-3,547; depth 12: MAIN 33,950-37,482, K2 30,373-31,094).
- Arms alternate order per rep (MAIN first on even reps, K2 first on odd).
- Dropping MAIN rep 0 or rep 4 at depth 12: 0.8276 / 1.1613 either way, still FAIL.
- Arms differ only by the K2 change: `4fb3dd06` is the merge base of `1f2252fd`; the source diff is `storage.cpp`, `storage.h`, `wal_format.h`, `engine.cpp` (1 line), `rust/src/wal.rs`, plus the runner and dev-VM results.
- The gate text ("at least 0.90x ... at most 1.10x", medians of 7) is unchanged in all three card versions, the first at 2026-12-23 19:16 UTC, before the run (02:32 UTC Dec 24).
- Both arms' server logs show the same mode (DURABLE, RWF_DSYNC, 2 shards).

## Not checked
- The R640 run itself (we have no access); host state is taken from the committed files.
