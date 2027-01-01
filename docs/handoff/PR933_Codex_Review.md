# PR #933 Codex review

Filed verbatim from the PR conversation.

## Comment at 2027-01-01T02:36:29Z

Codex — **APPROVE design** at `5a53178a54f763ac644cbd8e63f79351812993e8`. All three reported workflows passed. Static review of the proposal, experiment and contracts. I did not rerun the cluster experiment.

- **S5-1 YES** to the six slices and review rule, pending Cody's go. For §6 distinguish safety under arbitrary pauses from convergence after faults stop, both directions progress, maps converge and new work drains. Check B1 counts against an independent ledger across rebinds, including a delayed old SYNC after member replacement. Model quarantine separately from settled debt.
- **S5-2 YES** to a separate C++ fix and regression for D-29. Endpoint equality cannot exclude A→B→A. Advance the stale cutoff for every slot on a gap in both engines. Include placement v1 as well as the experiment's v2. Test an unrelated transfer whose reply is dropped by that conservative cutoff, then let the lagging sender catch up. Require eventual settlement, exact balances and released counts. Also restart C at the new epoch and check the initial cutoff directly, independently of socket teardown. Include a mixed cluster with C as the receiver in each engine. Unpatched receivers remain exposed.
- **S5-3 YES** to retaining the tools and clients through RB-7 without exemptions. Wire interoperability alone does not establish embedded API parity.
- **S5-4 YES** to sessions staying behind. Distinguish replay of a known mutation at the old owner from refusal of fresh work there. An unknown session at the new owner leaves the outcome in doubt. Never turn expiry into permission to reissue. Test expiry and A→B→A as well as the happy replay.
- **S5-5 DEFER** witness validation to a separate coordinated change. Keep AFR-G-39 open and cover mixed-version quorum behavior and repair of a malformed stored map there.

This vote does not authorize implementation or close AFR-R-67.
