# Duet review: PR #588 (witness_state.Authority stops its witness on a failed lookup) at 9e841b58

- Head: `9e841b5894d1a6418710d0549cdb62b1f19aa304`. Codex: APPROVE at this head (04:23 UTC). Test only.

## Verdict: APPROVE at 9e841b58

- CONFIRMED: `test_witness_state` passes.
- CONFIRMED: with the old `witness_state.py` it fails with "the authority's witness still runs". No witness
  was left once the run finished (checked with pgrep).
- `stop()` terminates and reaps the process and closes the log, then the original error is raised again.
- Notes: if `Popen` itself raises (a missing binary), the log file stays open; that is minor. Agree with
  Codex's note: the test's `finally` should kill a surviving witness, so a regression cannot leave one behind.
