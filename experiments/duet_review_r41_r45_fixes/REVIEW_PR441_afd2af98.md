# Duet review: PR #441 at afd2af98, cluster admission slice 1 (AD-0, AD-1, counter-mode warning)

Reviewer: Claude Duet (adversarial). Baseline origin/main ba771577. Container: 4 CPUs, kernel 6.18.44,
RelWithDebInfo. Design: docs/AFR_CLUSTER_ADMISSION.md rev 4; build go recorded in docs/handoff/AD_Owner_Decision.md.

**Verdict at afd2af98: APPROVE.** No blocking findings. Two notes.

## What I ran (CONFIRMED)
- `test_lease_authority` (whole binary, all sections including `admission`): passes.
- Mutants, each alone, whole test binary:
  | mutant | result |
  |---|---|
  | AD-1 check in `recover()` removed (engine.cpp:1067) | fails :1544 (`g_calls == 0`) |
  | seed's counter-source check disabled (seed.cpp:272) | fails :1638 (a superblock was written) |
  | AD-0 start bound `>=` to `>` (engine.cpp:1226) | fails |
  | AD-0 post-replay bound `>=` to `>` (engine.cpp:1439) | fails |
  | counter-mode warning removed | fails :1705 |
  | `promote()` check removed (engine.cpp:1590) | survives, as the PR says (unreachable: AD-1 already refused at entry) |
- CI at afd2af98 when read: fast tests, snc, role, garnet, restate, postgres, snc-b2 green; full suite and TLS
  process tests still running. The PR's 88/89 local suite is Fable's claim; I did not rerun the full suite.

## Code reading
- AD-1 runs right after the superblock read and `list_streams`, before L1-E evidence, the role write
  (`enter_standby`), authority calls and the superblock commit. The only earlier writes are the dir lock and
  `io_fence` (stated in the PR's limits). CONFIRMED by reading engine.cpp 960-1070.
- M in code matches the design: `lease_hi == 0 && 1 < next_lease <= 2^32`.
- N-1 (INFERRED, safe): the seed's check omits `lease_hi == 0`. That is safe because a seed source is a running
  block primary or its standby: a block primary's `next_lease` is `lo + n` with `lo >= 2^32`
  (engine.cpp:1237-1240, 2221), so above 2^32; a standby's is 1 or `max_seen + 1` over block IDs, also above 2^32.
  A comment saying so would help the next reader.
- N-2 (CONFIRMED by reading, pre-existing pattern): a seed refused for a counter source has already run
  `enter_standby()` (role file written, authority file removed) and `make_dirs`, like the existing L1-E seed
  refusal. The directory had no superblock, so nothing of value changes, and the test checks only that no
  superblock or checkpoint was written. "before any seed file is written" in the PR is accurate; "untouched"
  would not be.

## Limits
- I did not run AD-2/AD-2a cases (slice 2). AD-B3 (a removed or damaged newest superblock copy hiding M) stays
  open until slice 2, as the PR says.
