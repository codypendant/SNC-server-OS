# Track A counted run 1 (2026-12-01): seed-prefix deviation and results

**Status:** run 1 is a protocol deviation. It is kept as evidence and is not the counted result. The rerun with the
corrected card (started 2026-12-01) is the counted result, whatever it shows. This was decided and told to cody before
the rerun started.

## The defect (FACT)

- The VM card set `TRACKA_69b7fc951d2856bf92798eb67e9e234c97354d2e_EXPECT=…` instead of `TRACKA_FREEZE_EXPECT=…`. The
  freeze commit's text replacement of the placeholder `FREEZE` also renamed the variable (`f9363a46`).
- `tracka.batch` therefore saw no freeze expectation:
  - it skipped its own freeze check (`freeze_expect: null` in all nine manifests);
  - it left the seed prefix at `run.py`'s uncounted default, `tracka:8a0f787…`.
- All 1,006 `run.json` files carry `tracka:8a0f787304e6b9df2fdf3a2a93f24ab83f34db84:<point>:<i>`.
- HC-8 (Codex-approved) gives counted runs the prefix `tracka:<frozen commit>` so they never share a seed string with
  development and adequacy runs, which used `tracka:8a0f787…`. Run 1 repeats those seed strings.
- **Fixed in this commit:** the card exports `TRACKA_FREEZE_EXPECT`.

## What still held (VERIFIED from the archive)

- **Archive:** `tracka.tgz`, sha256 `a92561bb61c80b018b1bb00b31d60f801afbbde2591c5632bdca0f6aecf32591`, 1,006 run
  folders, `summary.json` `complete: true`, 5.71 VM hours. A copy is kept in the project files.
- **Freeze:** every manifest records commit `69b7fc9` with no dirty files. Every arm's git tree matches
  `FREEZES.md`, and the matrix, INTERFACES, policy and CRITERIA hashes match the freeze.
- **Verdicts:** re-running the frozen checker (`69b7fc9`) on every run folder reproduces all 1,006 recorded verdicts
  and clause lists exactly.
- **Runs:** no duplicate rows, no invalid repeats, and every harness status is `ended`.

## Run 1 results (deviation; not counted)

| Arm | Runs | Pass | Violation | Failed clauses (runs) |
|---|---|---|---|---|
| SNC | 94 S-M | 79 | 15 | O-4.calls 15 (F-2); O-1, O-2 UNSUPPORTED; O-5 UNSUPPORTED |
| DBOS | 114 | 72 | 42 | O-4.calls 28, O-4.model 14 |
| Restate | 114 | 72 | 42 | O-4.calls 42 |
| Temporal | 114 | 88 | 26 | O-4.calls 26 |
| LangGraph | 114 | 85 | 29 | O-4.calls 16, O-2.memory 10, O-4.model 8, O-1.one_reply 5, O-2.single_exec 5, O-4.model_used 5, O-3.tn_no_repeat 1 |
| dbos-s2r | 114 | 114 | 0 | none |
| restate-s2r | 114 | 114 | 0 | none |
| temporal-s2 | 114 | 114 | 0 | none |
| langgraph-s2r | 114 | 114 | 0 | none |

O-5 is exercised on the 20 S-AP runs of each competitor arm only. Step-2 line counts
(`experiments/tracka/classify/step2-count.json`): N lines DBOS 18 Python (classifier agreement 94.7%), 0 for the
others; totals are within the 1,000 Python and 1,500 Rust limits.

**Under CRITERIA's rows, if the rerun matched run 1 (INFERENCE, not a result):** row 1 for the frozen SNC candidate
(known before any run: O-5 UNSUPPORTED; O-4.calls also fails), and row 2, "SDK at most", over each of DBOS, Restate,
Temporal and LangGraph. Only the rerun decides.
