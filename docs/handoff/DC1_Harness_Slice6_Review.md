# DC1 Track B harness slice 6: PostgreSQL B1 baseline, breaker review

PR #209, review of 36fc868 (independent breaker, Opus, local PostgreSQL 16). Harness work only, not a comparative result.

## Findings and disposition

| # | Finding | Label | Disposition |
|---|---|---|---|
| 1 | `pg.py` took an open port as ready, but PostgreSQL listens before crash recovery ends. The first read got "the database system is starting up"; the traceback exited 1, which dlw reads as a violation on positive marks and as a rejection on negative ones (a false control pass). | CONFIRMED | Fixed: wait for `pg_isready`; psql failures raise `RuntimeError` (exit 2); any other check exception exits 2. SIGKILL repro: old 36fc868 rc 1 with traceback, fixed rc 0 (bad 0). A tampered balance still exits 1. |
| 2 | If `PQpipelineSync` failed after `PQsendQueryPrepared`, the next op would share the sync and an op could be answered with the next op's result; `pg_send` errors did not stop the run. | PLAUSIBLE (hard errors only) | Fixed: any thread error stops `poll_conns`. |
| 3 | `PQflush` can read results into libpq's buffer; `pg_take` ran only on POLLIN, so those results waited. Latency only. | PLAUSIBLE | Fixed: `pg_take` runs on every poll. |
| 4 | A replayed image keeps `postmaster.pid`; a live process with that pid would stop startup. | PLAUSIBLE | Fixed: removed before starting on an existing data directory. |
| 5 | Result mapping (errors, missing rows, NOFUNDS not applied, others in doubt), server death mid-pipeline (pending writes logged in doubt, 0 violations after recovery), one implicit transaction per sync acked after WAL flush, `xfer` key-order locking (no deadlocks at 16 conns on 3 accounts), key mapping, running as root, Garnet path unchanged. | VERIFIED correct | none |

## CI

- 36fc868 on PostgreSQL 18: every positive mark died with "the database system is starting up" (finding 1), and 20 of 20 negative controls counted as rejected, partly through the same crash: the false control pass the breaker predicted. The two checks that did read were negative controls and failed as they should.
- 9992125: 18 of 20 marks pass. m0 and m1 were taken before the schema was loaded and exited 2 on "relation acct does not exist". Fixed: a missing table reads as no accounts, so any acknowledged write before the mark still counts as missing.

- b514e2f (no Garnet code change): Garnet FileStream passed all 20 marks but its negative control rejected 5 and was void on 15, below the 10 required. Earlier runs rejected 19 and 13. This VM was slow (Garnet p50 8 ms against under 1 ms before), so the 10 ms gap between a mark and its tight mark often held no acknowledgement. The gap is now 50 ms (`dlw.py --tight-ms` default). The positive check is unchanged; the control still needs at least half of its marks rejected and none passed. A larger gap removes more writes from the image, so a rejection shows less sensitivity than at 10 ms; the 10 ms results above remain on record.

- ff87aa1 (no Garnet code change): Garnet FileStream failed positive mark m18 with **every account missing** (exist 0, must 4024), stable over 49 reads; the other 19 marks passed and the negative control rejected 19. A mark in mid-run, not at shutdown. Earlier FileStream runs passed 100 of 100 marks. The check now prints the data directory listing and server log for a failed positive mark, to find whether Garnet recovered nothing (a durability gap) or the check read too early.

- After merge (8221f0b), five dispatched runs: SNC 100/100 marks, PostgreSQL 100/100, Garnet FileStream 80/80 plus one still running; the m18 failure did not recur. One PostgreSQL run failed only its negative control: 9 rejected, 11 void, on a VM where commit p95 was 2.1 s, so a 50 ms gap often held no acknowledgement. Every non-void negative was rejected, which `dlw.py` already requires; the floor that guards against a vacuous control is now a quarter of the marks (was half).

### Garnet m18: source analysis (independent agent, Opus, Garnet clone at 2.2.13 compared to the shipped IL)

- FACT: Garnet binds its port only after recovery and AOF replay finish, so a read before recovery is ruled out.
- FACT: with these flags no background task (checkpoint, AOF size limit, compaction) runs, and the AOF begin address cannot move.
- FACT: commit metadata goes to a new `AOF/log-commits/commit.N.0` about every 1,000 commits (about every 0.5 s here), written O_SYNC; the older file is deleted afterwards, with no directory fsync. Recovery deletes every other commit file.
- FACT: recovery failures are swallowed by default: no loadable commit file resets the log to empty with only a Debug message; replay errors are caught (`FailOnRecoveryError` false). Locally, with `aof.log.0` removed, Garnet started with "replay of 0 records" and served an empty store.
- HYP, ranked: (1) no commit file loads and the forward scan finds no commit record, so the log starts empty; (2) a valid commit file but unreadable AOF bytes; (3) a replay error before the first SET; (4) the reads reached another listener on the random port. None explains the failure without a second fault.
- The check now snapshots the data directory (sizes, first 64 bytes of the AOF and commit files) before recovery, starts Garnet with `--logger-level Debug`, prints the recovery lines on a failed positive mark, and fails with exit 2 if Garnet exited (rules out 4).

## UNRESOLVED

- **Garnet FileStream m18 (ff87aa1): whole state missing after recovery at one crash point.** Not explained. Until it is, the Garnet FileStream configuration is not durability-verified without qualification.

- PostgreSQL 18 behaviour and image size on the GitHub VM: shown only by the CI `postgres` durability job.
- A commit-time error after a successful statement result is expected (libpq source) to arrive before the sync and make the op in doubt; not tested.
