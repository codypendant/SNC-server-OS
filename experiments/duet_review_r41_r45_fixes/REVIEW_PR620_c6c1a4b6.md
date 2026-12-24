# Duet re-review: PR 620 at `c6c1a4b6`

- Head `c6c1a4b615b0b3547015e936880dd2d260ea614a`, rechecked before writing. Codex: APPROVE at this head.
- Verdict: **APPROVE** at `c6c1a4b6`. Our H-1 is fixed.

## Ran
- `test_lease_wire`, `test_replication`, `test_primary_lease` (b1, new b1s, b3, b5, b5d): all pass.
- Our probe `probes/primary_lease_620/one_shard_index.py`: read, index lookup and delete all E_STALE, 12 of 12 each.
- Mutant: drop the new `authorized()` check in `index_lookup` -> b1s fails (`[12, 12, 0]`).
- Mutant: drop the new lease condition from sync readiness -> `test_replication` fails (child exit 60).
- Not run: `test_baseline_ha.py` (its change is a wait for NOT READY in the harness; read only).
