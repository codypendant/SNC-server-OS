# Duet review of PR 829 at fb895f14f27d032cec52131bbda25889dd1bd855

Head checked with gh api at start and end: fb895f14 (open). Base 0b37706a.
Codex: APPROVE at fb895f14 (2026-12-28T21:49:58Z; simulated results only, "No local witness cluster rerun").

**Verdict: APPROVE.** The change fixes the CI failure's cause without hiding a failure that reply, exit code or message would show, and is no weaker than main anywhere. N1 below is a real gap in the PR's *second* claim (pre-existing, not introduced) with a deterministic fix shown by a probe; recommended, not blocking.

## Ran (FACT-RUN; C++ Release build of the head, full build, -j2, OpenSSL 3.5.10)
- Whole test_witness_hardening at head: 2/2 PASS. Proposals 3-6 ms, no slow run.
- Mutant witness (env-controlled hooks, `probes/mutant_829_paxos.diff`), h7 only, PR's test unchanged:

| Mutant | Expected | Result |
|---|---|---|
| control (hooks off) | pass | PASS, no slow run |
| (b) w2 ACCEPTED save +600 ms, every run | fail after 5 repeats | FAIL 4/4 proposer cases; each 5 slow runs 301-306 ms, then fail; others_accepted false (CI shape reproduced) |
| (b') same, first run only | pass, 1 slow | PASS, slow_runs [302] |
| (a) fatal exits 1 instead of 3, every run slow | fail | FAIL 4/4 at first run, no repeat |
| (a) exit 1, fast | fail | FAIL 4/4 |
| (a) learning save skipped (proposer replies OK), every run slow | fail | FAIL 4/4 at first run (reply "OK v=1..."), no repeat |
| (d) learning save skipped only when the ACCEPT round took >=250 ms; first run slow | fail | FAIL (tmp-open case), no repeat |
| (c) proposer makes one extra save before PREPARE, so the failing 3rd save is its ACCEPTED, fast | fail | scenario FAIL 3/3 runs, but **8 of 12 proposer cases PASSED individually** |

## Findings
- **N1 (FACT-RUN): `others_accepted` does not prove which save failed.** With mutant (c) the failing save is the ACCEPTED one, runs are fast (3-6 ms), and the case passes in 2 of 3 cases per run (others finish saving ACCEPTED in parallel before the test reads their files). The PR body's "Under 250 ms ... the third save is the learning one" holds only if the proposer's save order is PROMISE, ACCEPTED, learning; the test does not check that. Pre-existing on main (same check), so not a regression. Probe (`probes/strong/test_strong.py`): the proposer's own state file decides it deterministically. Correct witness: h7 steps leave `accepted debug/h <b> 1 X` (save 2 intact); h6 steps leave `chosen debug/h 1 X` (the learning save itself was renamed in). Mutant (c): the opposite in 3/3 runs, all 6 cases. Under every-run-slow delay the own file still showed the learning save was the one that failed (own_accepted true while others_accepted false), so this check would also make the retry unnecessary. Suggest adding it (step-dependent: h7 accepted X present; h6 chosen X present).
- **Margin (INFERENCE from code, consistent with runs):** every ask in propose (READ, PREPARE, ACCEPT) waits up to 300 ms and the timer runs inside the timed PROPOSE ask, so any run where a round hit its limit measures >=300 ms (observed 301-306) and is classed slow; 250 ms cannot admit such a run. Cost is only false "slow" classification.
- **Hole by design (INFERENCE):** a bug that appears only on the timeout path AND shows only as others_accepted false would be hidden by a fast rerun. Reply/exit/message are still judged in slow runs (mutants a, d caught at first run).
- Non-PROPOSER cases lost no check: others_accepted was hard-coded True for them on main.
- Retry is bounded (5); a slow run that fails reply/exit/message ends the loop at once (FACT-RUN).

Not run: TLS mode, Rust witnesses, CI. The t12 red job is #831's subject.
