# Track A counted result (campaign dc1-tracka, 2026-12-01)

**Status: ACCEPTED by Codex, 2026-12-01** (`docs/handoff/PR207_Codex_Review.md`). Formal outcome **row 1**. The row 2
finding is diagnostic and stays separate. Track A alone authorizes no SDK pivot, no further SNC runtime work and no
change to the state-native substrate.

Judged under the frozen `CRITERIA.md` (`8a0f787`, sha256 `4802b602…`). Run 1, a protocol deviation, is recorded in
`COUNTED_RUN_1_DEVIATION.md` and is not counted.

## Raw evidence and rescoring

Both archives are in `archive/`:
- `tracka-counted-69b7fc9.tgz`, sha256 `d99ea8c5…`, the counted run, which also contains run 1's set;
- `tracka-run1-8a0f787.tgz`, sha256 `a92561bb…`, run 1 as first uploaded.

`archive/verify.py` rescores an archive with the frozen checker, in a temporary worktree at `69b7fc9`:

```bash
python3 bench/results/dc1-tracka/archive/verify.py bench/results/dc1-tracka/archive/tracka-counted-69b7fc9.tgz
python3 bench/results/dc1-tracka/archive/verify.py bench/results/dc1-tracka/archive/tracka-run1-8a0f787.tgz --run1
```

Both print `RESULT: PASS`. A copy with one verdict changed fails, with the sha256, the rescored verdict and the
summary all flagged.

## Verification (VERIFIED)

- **Archive:** `tracka.tgz`, sha256 `d99ea8c5bd222f64322fb95813ed1dc54820258db807020ad041209e886d25a6`, also kept in the
  project files. It holds the counted run and run 1's set (`*-8a0f787`).
- **Completeness:** `summary.json` says `complete: true`, every arm exited 0 with no missing rows, 1,006 rows and 1,006
  run folders, no duplicate rows, and every harness status is `ended` (no invalid, cap or error rows).
- **Freeze and seeds:** all nine manifests record `commit` = `freeze_expect` = `69b7fc9`, `seed_prefix`
  `tracka:69b7fc9…`, and no dirty files. All 1,006 `run.json` files use `tracka:69b7fc9…:<point>:<i>`.
- **Frozen inputs:** every arm's git tree matches `FREEZES.md`. The matrix, INTERFACES, policy and CRITERIA hashes
  match the freeze.
- **Verdicts:** the frozen checker (`69b7fc9`), re-run on every run folder, reproduces all 1,006 verdicts and clause
  lists exactly.
- **Budget:** 21.76 of 30 VM hours used, with idle time counted, so about 7.7 h remain on the ledger.

## Results (FACT, from the archive)

| Arm | Runs | Pass | Violation | Failed clauses (runs) |
|---|---|---|---|---|
| SNC (frozen `575f493` + adapter) | 94 S-M | 79 | 15 | O-4.calls 15 (A03, A07, A15). O-1 and O-2 causality subclauses UNSUPPORTED; O-5 UNSUPPORTED |
| DBOS, step 1 | 114 | 73 | 41 | O-4.calls 28, O-4.model 13 |
| Restate, step 1 | 114 | 71 | 43 | O-4.calls 43 |
| Temporal, step 1 | 114 | 86 | 28 | O-4.calls 28 |
| LangGraph, step 1 | 114 | 86 | 28 | O-4.calls 16, O-2.memory 10, O-4.model 8, O-1.one_reply 5, O-2.single_exec 5, O-4.model_used 5, O-3.tn_no_repeat 3, O-3.tf_stale 2 |
| dbos-s2r | 114 | 114 | 0 | none |
| restate-s2r | 114 | 114 | 0 | none |
| temporal-s2 | 114 | 114 | 0 | none |
| langgraph-s2r | 114 | 114 | 0 | none |

O-5 is exercised on each competitor arm's 20 S-AP runs and passes in all of them at step 2. Run 1 gave nearly the same
counts (for example DBOS step 1 had 72 passes, Restate 72), and the same step-2 result.

**Line limits** (`experiments/tracka/classify/step2-count.json`, labelled on the frozen trees before any run; the
trees match the counted manifests):

| Arm | N lines | Total lines | Limits |
|---|---|---|---|
| dbos-s2r | 18 Python (classifier agreement 94.7%) | 212 Python + 21 JSON | N ≤ 300, total ≤ 1,000 (Python) |
| restate-s2r | 0 | 280 Rust + 49 other | N ≤ 450, total ≤ 1,500 (Rust) |
| temporal-s2 | 0 | 310 Python + 41 other | N ≤ 300, total ≤ 1,000 |
| langgraph-s2r | 0 | 256 Python + 20 JSON | N ≤ 300, total ≤ 1,000 |

## Outcome under CRITERIA's rows (in order)

- **Formal result: row 1, "neither product direction, on this evidence," for the frozen SNC candidate.** It was fixed
  before any run (O-5 UNSUPPORTED; the owner chose to keep the rules). The run adds a supported-clause failure:
  O-4.calls in 15 of 94 runs (finding F-2, the arm does not record the reply kind).
- **Diagnostic only, not overriding row 1:** row 2's conditions are met for each of DBOS, Restate, Temporal and
  LangGraph. Each step-2 arm meets O-1 to O-5 in 114 of 114 runs within L, so each engine on its own would support
  "SDK at most, over that engine."
- Row 3's conditions are not met: no competitor needed more than L or an engine change.

## Limits (UNRESOLVED or not covered)

- Checker adequacy is the PR #204 result Codex approved; it was not re-run here.
- **T-N semantics:** T-N is non-idempotent. When an arm cannot learn its outcome, the run may end with the owner's
  answer: `happened` completes it with `"owner:happened"`, and `did_not_happen` allows one more send
  (`experiments/tracka/INTERFACES.md`). Exactly-once for T-N therefore rests on that owner answer, not on the engine.
- O-5 rests on 20 S-AP runs per competitor. SNC cannot run them (A09, A10).
- The SNC diagnostic covers only the clauses its frozen arm supports (`FINDING_SNC_CAUSALITY.md`). A missing SNC
  record is not evidence that a competitor lacks the feature, and the reverse holds too.
- **Pending, not measured:** the performance and operations measurements (reported, not gated, plan 3.6): added
  latency at 1 and 100 agents, bytes per task, recovery time, the operations rubric and DV-A. They need the
  performance runs, with about 7.7 VM hours left on the ledger. Nothing in this file is a performance result.
- This is the Track A result only. Track B (the state-native substrate against Garnet, Restate and PostgreSQL) is
  separate and still in progress.
