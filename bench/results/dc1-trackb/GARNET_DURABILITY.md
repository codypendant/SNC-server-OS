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

## Recovery defect: whole AOF discarded after a torn commit record (FACT, 2026-12-02)
- **Rate.** FileStream recovered with every account missing at 6 of about 2,440 crash points (ff87aa1 m18; garnet-repro runs 46906740797 m31, 46936017372 m33, 46986426317 m2, 46988609075 shards 12 and 15). The three hits with a captured image (m2, 12, 15) all end in the same torn record. The first three had no image captured, so their cause is inferred (INF), not checked. Every other crash point recovered every acknowledged write.
- **Cause.** The failing images end with a commit record cut off after its length (-40) and version (1) words. Garnet reads the missing body as zeros. That record passes `TsavoriteLogRecoveryInfo.Initialize`: the checksum of all zeros is 0, and the all-zero guard applies only to version 0. So it replaces the last good commit with UntilAddress 0, and recovery resets the log to empty. The only trace is a Debug line, "Unable to recover using any available commit".
- **Evidence.**
  - A captured failing image (run 46986426317) reproduces locally on every run.
  - Dropping its last 512 bytes recovers to tail 1,005,048 with every record.
  - Writing only `d8ffffff 01000000` after the last record of a good AOF empties recovery. Version 0 or 2 recovers everything.
  - `tests/test_garnet_torn_commit.py` checks this in CI and fails if a Garnet upgrade fixes it.
  - Source path (shipped IL and current upstream source): `TsavoriteLogScanIterator.ScanForwardForCommit` → `TsavoriteLogRecoveryInfo.Initialize` → `TsavoriteLog.RestoreLatestAsync` (UntilAddress == 0 branch).
- **What it means.**
  - The write path is durable: in every failing image the acknowledged records were on disk, and recovery without the torn tail restores them.
  - Recovery is not: Garnet 2.2.13 as shipped can lose every acknowledged write after a crash.
  - FileStream therefore does not pass the durability test without qualification. How to use it in B1 is an open decision.
- The torn tail is a legal crash state: an unacknowledged write of the record's last sector had not reached the disk.
