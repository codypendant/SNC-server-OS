# Track A freezes

Trees are authoritative (a rebase changes commit ids, not trees).

| Item | Commit | Tree | Date |
|---|---|---|---|
| CRITERIA.md | `8a0f787` | see docs/handoff/TRACK_A_Criteria_Freeze.md | 2026-11-28 |
| DBOS arm, step 1 (implementer + strengthening reviewer) | `652f8d5` | `arms/dbos` `ec71cbe` | 2026-11-28 |
| Checker, harness (integration versions, before adequacy) | `abf93ab` | `check` `c4190df`, `tracka` `a96b814` | 2026-11-28 |
| Restate arm, step 1 (implementer + strengthening reviewer) | `a0d8539` | `arms/restate` `bf8dc1e` | 2026-11-28 |
| Temporal arm, step 1 (implementer + strengthening reviewer) | `2555988` | `arms/temporal` `c41dd8e` | 2026-11-28 |
| LangGraph arm, step 1 (implementer + strengthening reviewer) | `c407364` | `arms/langgraph` `43fc819` | 2026-11-28 |
| SNC adapter, step 1 (runtime `experiments/ar1/ar1` unchanged since `575f493`) | `b596804` | `arms/snc` `0ab4dcb` | 2026-11-28 |
| DBOS step 2, shortest correct version (reviewer, from `arms/dbos`; 34/34 at seeds 0 and 1) | `db94c14` | `arms/dbos-s2r` `32f4556` | 2026-11-29 |
| Restate step 2, shortest correct version (reviewer, from `arms/restate-s2`; 98/98) | `23cc79b` | `arms/restate-s2r` `60661ad` | 2026-11-29 |
| LangGraph step 2, shortest correct version (reviewer, from `arms/langgraph-s2`; 98/98) | `23cc79b` | `arms/langgraph-s2r` `a581ee8` | 2026-11-29 |
| Temporal step 2 (implementer; 3 modified lines, 0 N; 34/34 at seeds 0 and 1) | `8223ffe` | `arms/temporal-s2` `3384077` | 2026-11-29 |
