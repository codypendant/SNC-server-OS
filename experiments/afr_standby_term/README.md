# AFR-R-60: a standby of an older term is READY but never promoted (reproduction)

Evidence for `docs/AFR_STANDBY_TERM.md`. Main at `b550718` (2026-12-27), C++ Release build, one cloud container, real
processes: the `Pair` of `tests/test_health.py` (sync pair, 2 shards per node, three witnesses).

| File | What it is |
|---|---|
| `standby_term.py` | The cases; its docstring lists them |
| `output_main.txt` | Nine cases on main, 3 runs each |
| `output_after.txt` | The five failing cases on the fixed build (PR 748 at `9bf81faa`, Release), 3 runs each: a returned node is promoted 12 of 12; without witnesses one primary 3 of 3 |
| `diag.patch` | Diagnostic only, **never to be merged**: logs each proof frame, two environment switches that relax a check, and `diag_set_term`, which rewrites a stopped node's superblock with another term |
| `output_diag.txt` | Four cases on main plus `diag.patch`, 3 runs each |
| `hold.py`, `output_hold.txt` | Recovery from a conflict hold at term 1, primary first or empty standby first, 3 runs each: `main` is `b550718`, `fol` the two-copy follow-up `edd16597`, `fixed` PR 748 at `9bf81faa` |

In `relaxed` and `relaxed_2` the log says `dropped` for what the unchanged check decides; the switch then takes the
proof anyway, which is why STATUS says `proven=1` there.

From the repository root, with a built tree (README) in `build/`; a case takes 15 to 30 s:

    PYTHONPATH=tests python3 experiments/afr_standby_term/standby_term.py build
    PYTHONPATH=tests python3 experiments/afr_standby_term/standby_term.py build plain

For the diagnostic cases, apply `diag.patch` in a separate worktree and build it there.
