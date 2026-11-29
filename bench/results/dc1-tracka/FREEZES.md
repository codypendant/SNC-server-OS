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
| **Counted campaign implementation** (Codex approved PR #204 rev 3; merge commit) | `69b7fc951d2856bf92798eb67e9e234c97354d2e` | see below | 2026-11-29 |

### Counted campaign freeze, `69b7fc9`, 2026-11-29

These are git trees at the merge commit. The arm trees are identical to the step-1 and step-2 freezes above.

| Component | Git tree or sha256 (prefix) |
|---|---|
| Harness `experiments/tracka/tracka` | tree `a4d71c6a35e9` |
| Checker `experiments/tracka/check` | tree `e0c81a2070ab` |
| HC-9 validation `experiments/tracka/validation/hc6` | tree `6c6e32ceceb7` |
| SNC adapter `arms/snc` and runtime `experiments/ar1/ar1` | trees `0ab4dcbc303a` and `1a6aef5a75fc` (unchanged since `575f493`) |
| Step 1: `arms/dbos`, `restate`, `temporal`, `langgraph` | trees `ec71cbed2684`, `bf8dc1ead645`, `c41dd8e7840f`, `43fc81953f8d` |
| Step 2: `arms/dbos-s2r`, `restate-s2r`, `temporal-s2`, `langgraph-s2r` | trees `32f455663f1d`, `60661ad6cc12`, `33840774e902`, `a581ee805eb0` |
| Matrix `docs/DIRECTION_COMPARISON_TRACK_A_MATRIX.csv` | sha256 `73b285ff8bea1308` (frozen value) |
| `CRITERIA.md` | sha256 `4802b60237d053f4`; byte-identical to `8a0f787` |
| `INTERFACES.md`, `policy.json`, `VM_BUDGET.json` | sha256 `0b4615bd848a79ac`, `cf8a9df5ce0b26ff`, `57e6bcdb2c42010b` |
| Counted seed prefix | `tracka:69b7fc951d2856bf92798eb67e9e234c97354d2e` |

Checked on a clean detached checkout of `69b7fc9`: `tracka.batch.manifest` passes the freeze check, with no dirty files, and reports the seed prefix above. The VM card is `experiments/tracka/vm/COUNTED_VM_CARD.md`. Each batch writes the full environment manifest on the VM: package versions and PostgreSQL, Python and kernel versions.
