# Claude Duet re-review: R640 bench card (#357) at b07fe21f

Reviewer: Claude Duet. Date: 2026-12-17 (UTC). Remote head of refs/pull/357/head
checked just before writing: b07fe21f. Scope: bench/tls_cost.py and
docs/r640/TB_S3_TLS_COST.md only (commits 7534fd66, b07fe21f on top of
b4cb3b8f). S3 code is not re-reviewed; my round-1 F1 note stands.

**Verdict: APPROVE at b07fe21f** (card and runner), with the limits below.

| Finding at b4cb3b8f | Now | How checked |
|---|---|---|
| D1 coverage check could not fail | Fixed | Code: flood_window() checks every sample interval inside the steady window [lo, hi]: both workers alive, no exception, attempts and ClientHellos rising; fewer than 3 samples is INCOMPLETE. f0/f1 are only recorded now. |
| D2 flood threads die silently | Fixed | Code: whole worker body in try, exception kept; runner raises RLIMIT_NOFILE to min(hard, 65536), INCOMPLETE below 4096; card checks the hard limit. **Tested:** extracted flood() and flood_window() from b07fe21f, ran two workers at soft limit 1024 against two local listeners: worker 0 died with EMFILE and was reported "dead", worker 1 stalled and was reported "sent no connects or ClientHellos". Both make the rep INCOMPLETE. |
| D3 only attempts counted | Fixed | Code: the cross-mode gate is now in-window ClientHellos sent whole per second and connections established per second, each >= 1000/s and within 25% between plain and TLS. |
| D4 net_bench left running on timeout | Fixed | Code: `finally` kills and reaps net_bench if still running, then joins workers and sampler, then stops the server. |

## Limits (not blocking)

- L1 CONFIRMED (code): "connected" is read at close with getpeername(), so it
  counts TCP connections the kernel completed, not TLS handshakes the server
  finished. "hellos" means a whole ClientHello was written to the socket, not
  that the server read it. The card's wording ("sent whole", "established")
  matches this.
- L2 CONFIRMED (code): hello_errors and errors are recorded but not gated.
  In my local test with listeners that never accept, the surviving worker had
  more hello_errors than hellos. On the R640 the server accepts, so I expect
  (INFERRED) this to be small; the run log will show it.
- L3 UNRESOLVED: I have not run the card on an R640. The R640's hard
  open-file limit is unknown to me; the card now stops if it is below 4096.

Nothing here changes frozen thresholds, reps, modes or CPUs (checked in the diff).
