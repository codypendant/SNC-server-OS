# Duet review: PR #759 at bd792ebbbcc09b82e2753549095c53d9730ce06f

Verdict: **APPROVE** at `bd792ebb`. Tests only; no assertion or timeout weakened that I could find.
Codex: APPROVE at the same head (static), two non-blocking notes; Fable agreed to carry them in the next push.
Head rechecked just before finishing: unchanged.

## Ran (RUN, Release build of bd792ebb)
- `test_tls_keep conn`: 5/5 pass.
- Client mutant (tools/ha.h `dial_keep`: the refused KEEP link closed late on another thread):
  20 ms late 5/5 **killed**, 2 ms late 5/5 **killed**, both at test_tls_keep.cpp:172 `s.total == 3 && s.peak == 1`.
- `test_intake` full: pass (1 run).
- F6 probe: every sender's WAL held 250 ms and 1000 ms at the start of the fill loop:
  PR's retry: 0/3 and 0/3 fail; with the retry disabled (old behaviour): 3/3 and 3/3 "child exited 4".
  This reproduces the PR's cause and fix on this machine.
- Evidence path probe for test_health_baseline: standby SIGSTOPped, primary SIGKILLed -> "timed out: the
  standby promoted"; the new printer ran (ha/0, both HEALTH, every log and trace), the AssertionError was
  re-raised unchanged, and no process was left running.

## Read
All three commits. Old vs new counting: the new server counts at accept the earlier links the client has not
closed (POLLRDHUP; an RST also reads as closed), so it measures the client, which is what "never two dials at
once" claims. The server threads no longer close their side; nothing in conn_tests relies on a server close.
F6 retry only runs while d's gate has not closed and for at most 30 s; exit 4 is still reached after that.
The F6 retry still retries any non-OK status at a sender (Codex's note); the kill, money-conserved and
drained checks are unchanged.

## Notes (non-blocking)
- As Codex: `pr.stop()` belongs in an inner finally in test_baseline_retry.run (the printer's helpers swallow
  OSError, so I found no path that raises today - INF).
- In test_health_baseline only AssertionError prints evidence; Cluster() setup failures do not (by design, fine).

## Not run
test_baseline_retry's evidence path, the TLS variants of both baseline tests, the full CI suite.
