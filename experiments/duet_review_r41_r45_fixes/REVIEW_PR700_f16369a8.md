# Duet review: PR 700 at `f16369a8` (S4: records, runbook and R2' text, docs only)

- Head moved from `970f7e68` to `f16369a8` during the review (Codex HOLD at 970f7e68, Fable's answer 00:33 UTC).
  Codex: no verdict on `f16369a8` yet at the time of writing.
- Verdict: **APPROVE** at `f16369a8`, two wording notes (not blocking).
- No product code changes versus 8789a4a2 (= merged #696), so the build at 8789a4a2 was used.

## Ran
- `case3.py 1` 2/2: exit 9, "standby ahead ... yielding"; `case3.py 0`: 1009, READY. `reverse.py 1` and `0`:
  not promoted, record unchanged. `restore_b.py` 2/2: every acknowledged write kept, READY, failover. All as the PR says.
- Runbook step 3, keep the primary's copy, which the PR marks INF (not run). Duet probes in
  `probes/restart_yield_s4_700/`:
  - `keep_primary.py` (970f7e68 form: clear standby, remove ha-hold, `--resume-single-copy 0`): 2/2 serves the kept
    copy, reseed READY, failover keeps every acknowledged write.
  - `keep_primary_empty.py` (f16369a8 form: empty standby first with `--space-uuid`, remove ha-hold, plain start,
    no override): 2/2 the primary serves without the override, balance equals the kept copy, READY, failover with
    every acknowledged write. This also runs the new step 1 sentence (an empty standby answers as behind).

## Read
- Exit table checked against `tools/snc_server.cpp` 1190-1470: 1, 2, 5, 6, 7, 8, 9, 10, 11 match.
  Exit 10 does write the hold before NOT READY, and NOT READY is asked once with the reply ignored, as now stated.
- Step 5 (FORCE only on the named node at exactly term + 1): `tests/test_promote_guard.py` g1 refuses unnamed FORCE
  and term + 2 (read, ran in #692's review).

## Notes
- N-1 (wording): step 4's condition "the record was READY when the primary stopped" is not something the operator can
  read after the fact. Inferred: what step 0 actually gives is the current record (`degraded` flag). Suggest phrasing
  it as what the step 0 read shows, and saying what to do if it can't be known.
- N-2 (wording): step 1 says the override is refused "if any shard answered ahead or in conflict". Ahead exits 9;
  a conflict exits 10 and writes `ha-hold` even with the override (code read). "Refused" undersells the hold.
