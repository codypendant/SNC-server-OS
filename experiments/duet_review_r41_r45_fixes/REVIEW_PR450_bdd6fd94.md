# Duet review: PR #450 at bdd6fd94 (test_port_auth_client prints node logs on failure)
Baseline: main 164300d7 (PR base). Reviewed 2026-12-18 23:2x UTC.

## Also checked: the #445 merge
- 164300d7 (squash of #445 onto 5ea8719b) has the same tree as the approved head e7146231, apart from
  docs/handoff, which matches main's 5ea8719b exactly. CONFIRMED (`git diff` of both is empty).

## #450
- Test-only: 12 added lines. On any exception in a case, `main()` prints the last 80 lines of every
  `*.log` under the case's work directory, then re-raises. CONFIRMED by reading.
- Forced failure (c4's term assert changed to "99", run against the #445 build b445b): the test failed
  with rc=1 and printed a.log, b.log, w1.log, w2.log, w3.log before the assertion. Those are all the
  logs the case writes. CONFIRMED.
- Logs are dumped after the case's own `finally: pr.stop()`, so the processes have stopped and flushed.
  CONFIRMED by reading.
- Notes (not blocking):
  - N-1: the witnesses' `*.state` files are not printed; they may help with a quorum question.
  - N-2: an error inside `dump_logs` (an unreadable file) would replace the original error. A try/except
    around each file would keep it.
- What this does not do: it does not explain the c4 failure on #445; c4 stays UNRESOLVED.

**Verdict at bdd6fd94: APPROVE.**
