# Garnet durability under dm-log-writes (B1 baseline, slice 4)

This is a harness result, not a comparative result.

- Workflow run: https://github.com/codypendant/SNC-server-OS/actions/runs/45083258684 (PR #193, head 284e771), on a GitHub-hosted ubuntu-24.04 VM.
- The loop device runs with write back and fua 0, as in `docs/DIRECTION_COMPARISON_PLAN.md` 4.1.
- Garnet 2.2.13 runs `bench/garnet` with `--aof --aof-commit-freq 0 --aof-commit-wait`.
- The load is `resp_bench` at 2,000 ops/s for 16 s after a 2 s warm-up: 50% transfers, 20% reads, 3,000 accounts.
- There are 20 marks, each with the stale-image negative control.

| `--device-type` | marks failed | negative controls rejected / void | verdict |
|---|---|---|---|
| Native (the Linux default) | 19 of 20 | 19 / 1 | **FAIL**: loses acknowledged writes |
| RandomAccess | 19 of 20 | (same pattern) | **FAIL** |
| FileStream | 0 of 20 | 19 / 1 | **PASS** |

FACT, from the run logs:
- **Native and RandomAccess.** For the first 9 marks after the load, the replayed image held none of the 3,000 accounts, although every create had been acknowledged. Later marks held the accounts but lacked hundreds to thousands of acknowledged deposits and transfers.
- **FileStream.** Every mark was exact. The negative control rejected every image that was missing 14 to 19 acknowledged updates.

INF: Native and RandomAccess acknowledge a commit before any flush or FUA covers it, so the data can sit in a volatile cache. This matches the source reading in `docs/research/TRACKB_PREREQUISITES.md`, which found that Native never flushes and FileStream opens its files with O_SYNC.

Since this run, Native and RandomAccess are expected to lose writes in CI, and they serve as a second negative control (`.github/workflows/durability.yml`). resp_bench also sends reads on their own connections, so a read never waits behind a write's AOF commit (review finding 1, `docs/handoff/DC1_Harness_Slice4_Review.md`).

## Consequence (plan 4.2 gating order, unchanged)
- Garnet Native fails the durability test, so its numbers are diagnostic only.
- Garnet FileStream is the gating Garnet configuration, and only configurations that pass this test may be screened or counted.
- The R640 runs each counted configuration only with the binary hash, configuration and command line that passed here.

## Changes to the test since this run (2026-12-02, PR #209 and #210)
- **Negative-control gap 10 ms → 50 ms** (`dlw.py --tight-ms` default). The run above used 10 ms. With 50 ms the stale image lacks more acknowledged writes, so a rejection shows less sensitivity than at 10 ms. Reason: on a slow GitHub VM the 10 ms gap often held no acknowledgement (void). Codex (PR #209 review) requires this to stay documented.
- **Non-void floor 1/2 → 1/4 of the marks.** Every non-void negative must still be rejected.
- Positive marks are unchanged.

## Open: whole-store loss at one crash point (UNRESOLVED)
In CI run 46795286597 (PR #209 head ff87aa1), FileStream recovered with every account missing at one positive mark (m18; exist 0, must 4,024). About 280 other FileStream marks before and after passed. Until this is explained, FileStream is not durability-verified for the decisive B1 comparison (Codex, PR #209 review). Investigation: `docs/handoff/DC1_Harness_Slice6_Review.md`.
