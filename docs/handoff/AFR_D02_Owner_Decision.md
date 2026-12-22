# Owner decision: AFR-D-02 end-of-log design (docs/AFR_D02_END_OF_LOG_DESIGN.md)

- **Date:** 2026-12-22 13:24:36 UTC
- **Decided by:** cody, in the project chat
- **Recorded by:** Claude (Claude Code), 2026-12-22
- **Subject:** `docs/AFR_D02_END_OF_LOG_DESIGN.md`, merged as PROPOSED in PR #553 (`406027e3`, from `ba1f4f3a`), with
  Codex APPROVE (PR comment 7950115780) and Duet APPROVE (`cc6607c7`,
  `experiments/duet_review_r41_r45_fixes/REVIEW_PR553_ba1f4f3a.md`) at that head.

## What cody said (verbatim)

13:24:36 UTC: "Yes, I'll go with your recommendations on all 6."

## What the yes answered (the coordinator's reading, not cody's words)

It answers the coordinator's project chat post of about 12:09 UTC, which listed D02-1 to D02-6, each with a yes
recommendation, and closed (verbatim): "If you say yes to all six, I'll take that as the go to build 1, 4 and 6
together as the format change in both engines, with Codex and Duet on every slice and your merge tap. Items 2 and 3
stay design and measurement, and they come back to you." Any R640 run still needs cody's own go.

## What is recorded

| Item | Status |
|---|---|
| D02-1 flush frames, the end-of-log rule, HeaderFirst, format 2 for WAL, checkpoint parts and superblock, in both engines | **ACCEPTED; build authorized** |
| D02-2 rule PY for replicated groups | **ACCEPTED as a direction only.** No code until its own design slice closes the reverse case, the unavailable peer, divergent histories and degraded transitions, and cody approves it |
| D02-3 single-copy candidates (spaced mirror, K2) through separate gates, coverage first, cost second; UNRESOLVED if none qualifies | **ACCEPTED as the process.** Harness, offline qualification and the R640 run each need their own approval; R640 needs cody's go |
| D02-4 four-slot superblock record and refusing unknown formats (R-32) | **ACCEPTED; build authorized**, in the same format change |
| D02-5 K2 kept available, R-CHAIN deferred | **ACCEPTED** |
| D02-6 AFR-R-50 recorded as a constructed state, fixed by D02-1's HeaderFirst | **ACCEPTED** |

## What it does not authorize

- No build of PY, the mirror or K2, and no harness or R640 run.
- No change to G-14 or any frozen contract. The single-copy U-a/U-b case stays UNRESOLVED until a candidate qualifies.
- No carrying of v1 data directories forward. Format 2 refuses them, as D02-1 states; any migration tool is a
  separate decision.

## Build plan (one PR per slice; Codex and Duet at the exact head; cody's merge tap)

1. C++ format 2 and HeaderFirst: take-time header with `RWF_DSYNC`, `renameat2(RENAME_NOREPLACE)`, directory
   `fsync` before the first flush; B.4 spare recovery (fixes AFR-R-50); unknown formats refused.
2. C++ flush frames and the end-of-log rule (5.1, 5.2 steps 1-3).
3. C++ four-slot superblock record (5.4).
4. Rust core: the same format and rules, with the differential test against C++.

Slice order may change if a smaller cut appears; anything that needs a wire, contract or further format change
goes back to the coordinator first.

## Notes carried into the build reviews (from PR #553)

- Codex: classify every stream read-only before any B.4 cleanup or adoption, so a later refusal preserves evidence;
  qualify B8 and D02-1 as needing a surviving later frame (a one-block newest flush can lose both frames under U-b);
  tests check fork and waitpid success and the expected diagnostic.
- Duet: say which inputs reach B.4's refuse case (not a crash alone, since spares are created `O_EXCL` and fresh);
  state the U-a exposure in bytes (C++ has no per-flush cap: up to 1 GiB, about 30 MiB under S1 admission); a mirror
  would need a stated cap or another spacing rule.
