# Duet review: PR 696 at `9162c76e` (S3 rev 2)

- Head rechecked. Codex: HOLD at `9162c76e` (22:27 UTC), point 1 being the unlearned-record waiver.
- Verdict: **HOLD** at `9162c76e`. The three gaps from `cf062cdf` are fixed; the new waiver loses acknowledged writes.

## Ran (Release build of the head)
- `test_restart_classify` passes; `test_restart_yield.py` 2/2 (10 cases, incl. `yread`); `test_promote_guard` and
  `test_lease_growth` pass.
- Override parsing: `abc`, `1x`, `""`, `-1`, `" 2"` and `99999999999999999999` are each refused by name.
- **F-1, the unlearned-record waiver loses acknowledged writes (FACT-RUN, 2/2; control 1/1).** Probe
  `probes/restart_yield_696/unlearned.py`: the supported static pair (PL-6/B: sync, `--replica-timeout-ms 0`,
  `--leases`) acknowledges 300 creates; both nodes are killed; the primary's newest flush block is zeroed; the pair
  is re-added under a never-used group (the #688 step, `--group 7=...`); the primary restarts with `--witness`, the
  standby still down. It serves, and reads of the acknowledged set fail: 1,435 and 674 errors in two runs. Control
  without the damage: serves, 0 errors. Under a learned record the same restart exits 11 (y19). Ask: remove the
  `learned=false` waiver (an unanswered standby never serves, as BP-4 says), and handle `test_lease_growth` t4's
  first growth some other way, for example by requiring `--resume-single-copy` there.

## Read
- `cf062cdf` gaps: a failed first superblock read refuses (yread); `--rejoin` with the override is refused before any
  rename (g17); T27c/T28 now in the classifier unit test; y21 kills node 0 before node 1 restarts.
