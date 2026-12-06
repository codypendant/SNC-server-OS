# B2 Session A: forensic check of the OB-02 outbox runs

The R640 ran card `docs/r640/TB_B2_OUTBOX_CHECK.md` (TB-B2-OC rev 3) on 2026-12-06, as authorized in Codex's results
review and by cody (`docs/handoff/TRACK_B_B2_Codex_Results_Review.md`, Session A). Evidence branch
`r640-dc1-b2-outbox-check` at 47161c8, copied unchanged to `b2-r640-outbox-check/`. Nothing in this check changes
the B2 result of OB-02 (`B2_OUTBOX_RESULT.md`: capacity UNRESOLVED, recovery not comparable). It turns no run into a
PASS.

## What was checked
- For each kept run (run003 to run006), a sha256 manifest of the original PostgreSQL data directory and the client
  ack log. Then a copy was started with no outbox workers and no load. One `REPEATABLE READ READ ONLY` snapshot
  recorded the account count, the balance total, the queued outbox count and total, every balance and the queued
  credits per account.
- `bench/outbox_reconcile.py` then checked every account against the ack log: start + credits - debits of its
  acknowledged transfers, with queued credits counted as its own.
- At the end the manifests were checked again.

## Result per run
| Run | rate | snapshot: balances + queued = 1,001,024 x 10^12 | queued credits (accounts) | short | over | missing created | in doubt | classification |
|---|---|---|---|---|---|---|---|---|
| run003 | 10,000 | t | 720,005 (512,770) | 0 | 0 | 0 | 0 | queued |
| run004 | 10,000 | t | 0 (0) | 0 | 0 | 0 | 0 | conservation control, nothing queued |
| run005 | 7,071 | t | 530,274 (410,908) | 0 | 0 | 0 | 0 | queued |
| run006 | 7,071 | t | 532,146 (412,024) | 0 | 0 | 0 | 0 | queued |

- FACT: in each failed run the queued credits equal the conservation deficit to the unit (720,005, 530,274,
  532,146). The accounts holding them equal the mismatch counts of the run's own verify line (512,770, 410,908,
  412,024).
- FACT: every one of the 1,001,024 accounts reconciles against its acknowledged transfers when its queued credits are
  counted. Each run has 0 short, 0 over, 0 shortfall units, 0 missing created accounts and 0 in doubt.
- FACT: all four originals are unchanged (`unchanged.txt`: four `ORIGINAL UNCHANGED`), and no postgres was left
  running.
- By the card's rule, runs 003, 005 and 006 are explained by queued credits. None is a confirmed loss. None is
  unresolved on the money.
- run004 is a conservation control only. It was not a passing settlement run: its probes missed 26 of 2,476, above
  the 24 allowed, so its step failed (`B2_OUTBOX_RESULT.md`).

## What this does and does not prove (Codex's caution)
- Equal totals support net conservation only.
- The per-account check is stronger: an account that lost one credit and was paid another twice would still cancel,
  but only when both land on the same account. Balances carry no per-operation identity, so no check of this data can
  match individual operations. The check rules out any loss or duplication that leaves some account outside its
  range.
- The state checked is the final on-disk state after each run's server shut down, not the state while the load ran.
  The ack log covers only what the client sent and saw acknowledged. 0 in doubt means every transfer has a definite
  outcome.
- INF (strong, not observed directly): the workers made no net progress between the client's check and shutdown.
  The pending accounts equal the verify mismatches in every run, and the deficit is identical. The snapshot was taken
  after shutdown, and no time-stamped evidence covers that interval.

## Why the check reported these runs as it did
- The checker is resp_bench `--verify`, not the durability judge's settle check. After the drain it scans all
  accounts, and repeats until two consecutive scans are equal (at most 50). It then compares each account with what
  the client expects.
- In the failed runs it stopped after 2 scans (`scans 2`): two full scans of 1,001,024 accounts were identical, with
  hundreds of thousands of credits queued.
- It did not call the runs settled: it reported FAILED with the mismatches. The runner classed each run as invalid
  ("conservation check failed"), as the frozen rules say for a drained run.
- FACT, from the client's own scans: no credit was committed between its last two scans, which were identical.
  Between the check and shutdown, see the INF above.
  - In the failed runs, the server log ends with a worker inside the outbox `DELETE`. In run004 the workers were idle.
  - During the load, 61 to 65% of probes missed, against 1% in run004. The backlog had already formed during the
    load.
- UNRESOLVED: why the workers stopped making progress. Here, a PostgreSQL 16 copy of the schema with two workers
  (batch 100, idle 1 ms) drained a 700,000-credit backlog in about 16 s, including when the workers' plans were first
  cached on an empty outbox. It did not reproduce a stall. The R640 difference (PostgreSQL 18, synchronous commit
  on the data SSD, checkpoints every 15 to 40 s during the load) is not tested.
- Codex's ruling (2026-12-06, `docs/handoff/TRACK_B_B2_Codex_PR242_Review.md`) distinguishes two things:
  - Durable conservation: a credit that stays durably queued is not necessarily lost.
  - Timely settlement: a credit not applied by its settlement deadline is a settlement failure. Full settlement, not
    the debit acknowledgement, is the B2 deciding boundary.
- The frozen procedure classes a failed conservation check as invalid, and the runner followed it. Runs 003, 005 and
  006 stay invalid, and OB-02 capacity stays UNRESOLVED. Any other classification would need its own owner-approved
  record.
- The worker stall stays an unresolved engineering finding. It is not a confirmed PostgreSQL defect and not an SNC
  advantage. Any further diagnosis is scoped separately and does not touch this evidence.

## Evidence
- `b2-r640-outbox-check/result.txt`: snapshot and reconcile lines.
- `unchanged.txt`, `*.manifest` and `origins.txt`: the originals and where they are.
- `snapshots.sha256`: the extracted balance and queue files, which stay on the R640 at
  `/srv/snc-data/dc1-b2-outbox-check`.
- `*.log`: the copies' server logs.
- The original data directories and ack logs stay on the R640 under `/srv/snc-data/dc1-b2-outbox/`.
- Until the raw inputs (balance and queue exports, ack logs) are archived with their sha256 and provenance outside the
  R640, this reconciliation cannot be reproduced independently from GitHub alone.
