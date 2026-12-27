# Duet review: PR 713 at `0191d8bd` (two-copy default rev 2, proposal and evidence)

- Head moved from `a18ee040` (Duet and Codex HOLD). Codex: APPROVE at `0191d8bd` (05:44 UTC).
- Verdict: **APPROVE** the proposal. TC-1 yes, TC-2 yes (cost as now stated), TC-3 yes, TC-4 yes, TC-5 yes,
  TC-6 defer to a separate build go.

## Ran (`repro.py` on a main build, one run each)
- standby 0: the held write gets no OK in 12 s, every read E_STALE, then the same request answers OK once the standby
  is back. resume default: OK on one copy after 2.0 s, balance 1003 as expected. resume 0: waits, then OK after the
  standby is back. Asymmetric: surviving node at the default acknowledges alone (standby default/0); surviving node at
  0 waits (standby 0/default). All as the PR says. The scratch build of section 5 is not in the repo: not run.

## Read
- TC-3 now ships strict only, with `m = 1` left to a separate group-record design (7.1); missing value means 2.
- TC-2's read promise depends on the build recording NOT READY while it waits (today's timeout-0 control loses all
  reads to E_STALE, section 5 point 2). The proposal says so.

## Note
- N-1 (for the build plan): the AFR-R-56 runbook in `docs/REPLICATION.md` relies on today's behaviour. Step 1
  ("standby gone for good": start with `--resume-single-copy`) would no longer serve writes until the new standby is
  seeded, and step 2's standby-first growth and step 4's restore start standbys that, per section 9's
  `test_lease_growth` failure, have no `--replica-of`, which TC-4 would refuse. Section 9 lists REPLICATION.md only
  "where a promoted node runs alone"; the runbook steps should be on that list.
