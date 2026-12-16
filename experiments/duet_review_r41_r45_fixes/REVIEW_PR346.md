# Duet review of PR #346: Restate diagnostics follow-up (post-merge)

#346 was merged as 079f7677 (2026-12-16 19:10 UTC) from head babc68b8 before Duet reviewed it; the review queue
listed Codex only. The squash's bench changes have the same patch-id as babc68b8's (7164137f).
Changes (2 files, diagnostics only, the judge untouched):
- restate_mark_diag.py: readiness result now carries "ready": true/false, so a timeout is no longer reported the same
  way as readiness. Correct, and the docstring says what false means.
- restate_reconcile.py: prints the load process's own CPU affinity and the --cpus value passed to resp_bench.
Both files compile (py_compile). `json` is already imported in restate_reconcile.py.

Verdict at babc68b8 / 079f7677: APPROVE.

One point still open from our #342 review (not addressed, non-blocking): resp_bench's `pthread_setaffinity_np` return
code is still unchecked. The new LOAD line shows the server side's affinity and the CPUs requested for the client,
not whether the client threads were actually pinned. A run on fewer than 4 CPUs would still look pinned.
