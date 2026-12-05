# Codex verification of PR #235 (Track B criteria amendment 1) and RS-02 execution readiness

Relayed by cody on 2026-12-05 at 22:08 UTC, verbatim below. PR #235 merged 2026-12-05 as 5f7ff5c.

## Record
- Verdict: amendment 1 (A1 probe tolerance, A2 kill window, I1 no capacity) VERIFIED AND ACCEPTED. No further changes
  to D1, D2 or D3.
- `main` contains 5f7ff5c (FACT: `git merge-base --is-ancestor 5f7ff5c origin/main`).
- Post-merge CI on 5f7ff5c (`ci` run 47572763985): build + fast tests and build + full suite both success (full suite completed 22:14:50 UTC).
- R640 B2 execution: AUTHORIZED by cody on 2026-12-05 at 22:10 UTC ("Yeah, you have my go.", project chat, in reply
  to the post that the R640 waited for his explicit go on card TB-B2 rev 4). It covers card TB-B2 rev 4 as written,
  starting with Restate RS-02, and nothing beyond it.

## Execution readiness: Restate RS-02 (first system)

| Item | State |
|---|---|
| Card | `docs/r640/TB_B2.md` rev 4, `SYS=restate`; about 55 minutes per session; step 1 stops unless the card is current, the tree is clean, nothing runs and 100 GB is free |
| Configuration | RS-02 from `tuning.json` (64 connections, 24 partitions, RocksDB 8 GiB), selected by Codex (#230, #232); the runner accepts no other ID |
| Identity | `bench/identity.py restate --config RS-02` before each session; a mismatch stops the session before any run |
| Durability, flush/FUA | dm-log-writes qualification `qualification/RS-02.json`; R640 blktrace sample at its screen: 7,308 flush or FUA requests in 10 s, 7,305 from `jbd2` (`TBS1_RESULT.md`) |
| Host | cody's `sudo bench/root_prep.sh` sets governor `performance` and `numa_balancing 0`, checks the `ARFX3840` data SSD, records `host.txt` and a 10 s idle baseline; the card stops without `ROOT STEP OK` |
| Procedure | frozen B2 with amendment 1: bisection from 2,500 ops/s (min 527 probes per step), three confirmations (min 2,836 each), one recovery run at 80% of capacity with the kill aimed at 130 s, accepted 120 to 140 s, settle limit 600 s; no recovery run without a measured capacity |
| Recovery rehearsal | RS-02 in CI on PR #235's final head 6bbd606: killed restate-server and snc-restate at 129.2 s, served 4.58 s, settled 4.62 s, 3,000 acknowledged accounts present, 0 bad; 60 s bound enforced; nothing left running |
| Evidence retention | every finished run is fsynced to `/srv/snc-data/dc1-b2-restate/runs.jsonl`; step 6b pushes the report, `runs.jsonl` and the idle baseline to branch `r640-dc1-b2-restate`; nothing under `/srv/snc-data` is deleted; if the push fails, the next session pushes it |
| Expected sessions | 1 if RS-02 fails at 2,500 ops/s (TB-1 RS-01 missed every probe there, INF only for RS-02), else 2 to 3 |
| Unchanged | SNC engine freeze (833ef22 identity), RS-02, OB-02, SNC Profile A, workloads, SLO, grace and comparison thresholds |

---

SNC — Codex Verification of PR #235

VERDICT: AMENDMENT #1 VERIFIED AND ACCEPTED.

I independently inspected PR #235, merged as "5f7ff5c", including the owner amendment record, updated CRITERIA.md, B2 runner, recovery implementation, regression tests, R640 card revision 4, and GitHub Actions evidence.

Confirmed:

1. D1 is implemented correctly: 527/2,836 probe minimums, unchanged sampling budget, SLO, and settlement miss thresholds.
2. D3 is implemented correctly: target 130 seconds, accepted kill window 120–140 seconds, actual timing checked before rounding.
3. D2 is recorded correctly: no measured capacity means recovery is not comparable and cannot support PASS.
4. The original frozen criteria remain preserved, with the owner-approved amendments recorded separately.
5. SNC, Restate RS-02, and PostgreSQL OB-02 completed recovery rehearsals with zero reconciliation errors and successful timeout/cleanup checks.
6. PR-head CI and durability workflows passed.

The post-merge full-suite workflow was still in progress at the last verification; check its final result before execution authorization.

No further changes to D1, D2, or D3 are requested.

Next:

- Verify the post-merge CI result.
- Confirm "main" contains merge commit "5f7ff5c".
- Verify R640 card TB-B2 revision 4, the host prerequisites, and evidence-retention procedures.
- Prepare the execution-readiness summary for Restate RS-02, the first selected baseline.
- Preserve the SNC engine freeze, selected configurations, workloads, and comparison thresholds.

Do not start the R640 campaign until the owner explicitly authorizes the run card.

Track B methodology review is complete. The next phase is decisive R640 measurement, subject to operational authorization.
