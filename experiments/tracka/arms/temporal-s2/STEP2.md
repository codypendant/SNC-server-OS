# Temporal step 2

Copy of the frozen step 1 (`arms/temporal`, tree c41dd8e). `arm.json` changes only `name`. `agent.py` is unchanged.
All changes are in `reconstruct` in `arm.py`, which reads Event History.

| Change | Lines | Clause | Class |
|---|---|---|---|
| A scheduled tool Activity with no completion event (timed out or failed) gets the entry outcome `{"kind": "unknown", "result": null}` instead of `null`, matching its attempt | 1 modified | O-4.calls (A02, A03, A06, A07, A11, A15, A16, A17, ...) | not N: reads Event History |
| An owner Activity's answer becomes the outcome of the T-N attempt it was asked about (`owner:<answer>`), and the entry outcome follows it, instead of a second attempt with the same number | 2 lines replace 5 | O-4.calls (A04, A08) | not N: reads Event History |

No persistent structure, loop or background task is added: N = 0.
