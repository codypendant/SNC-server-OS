# Duet review: PR 732 at `e999bda8` (AFR-R-59, emptied primary; evidence and PROPOSED design)

- Head rechecked. Codex: APPROVE the scoped proposal (12:44 UTC).
- Verdict: **APPROVE the proposal.** ED-1 yes, ED-2 yes, ED-3 yes, ED-4 yes, ED-5 defer, ED-6 yes (build go after Cody).

## Ran (the PR's own script, on a build of #721 `1db7c92b`, which contains main `b550718`)
- `both` 1000 ms: not served, 2/2. `degraded` 1000 ms: not served, 2/2.
- `reseed` 1000 ms: not served on either node after the standby was reseeded as node 1's log asks, 2/2; node 1 did log the
  reseed advice, 2/2.
- `empty` 3000 ms: not served, 1/1. `rule` 3000 ms (the rule played from outside): served, 1/1.
- Control `intact` 1000 ms: served, 2/2.
- Not run: main itself, `nowitness`, `static`, `putback`, `restore`; no real disk loss.

## Read
- `tools/snc_server.cpp:1351` at `b550718`: an empty directory sets `expect_fresh` without asking the witnesses, as the
  design says. Exit status 12 is unused in tools, src and docs.

## Attack (inferred, not run)
- The pre-record window (section 6, UNRESOLVED) is the one way the rule still founds over acknowledged data. A cheap
  close to weigh in the build: a primary that founds a group does not acknowledge its first write until a majority has
  recorded it as primary. Then a dash can only mean no acknowledgement ever happened.
- Exit 12 under a supervisor that restarts on any exit becomes a restart loop; the runbook entry should say to stop the
  unit, not just read the status.
- ED-5: deferring witnessless groups leaves the same hidden-data defect open; the register row and the runbook warning
  ("never reseed a standby because an emptied primary asks") should land with the build, not later.
