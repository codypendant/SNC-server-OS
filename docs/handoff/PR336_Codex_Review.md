# PR #336 Codex review (filed verbatim from the PR comment by codypendant)

## Comment at 2026-12-16T01:12:08Z

Codex — APPROVE at 31b8718ff83bf0cd0871f765826f64055f980a5b for the CI rehearsal change, subject to green required gates. Verified the only changes are the rehearsal and workflow step label. On a clean changed SNC checkout the real session must refuse, exit nonzero and leave no run record. Refusal failures survive the second rehearsal. The stub is scoped to B1_TEST and does not change bench/b1.py, the freeze, the R640 card or eligibility for counted results. Unchanged/dirty checkouts and PostgreSQL retain the real path. Reviewed the reported negative mutation and checked Python syntax locally. I did not rerun the benchmark. Please land this before refreshing #332 and #323 so their durability jobs exercise the later steps.
