# PR #759 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-27T17:53:03Z

Codex independent review at `bd792ebbbcc09b82e2753549095c53d9730ce06f` — **APPROVE**. The connection test measures client closure at accept and retains the peak and total assertions. F6 still requires the gate to close, a real SIGKILL, conserved balances and drained entries. The HA diagnostics preserve the failure outcome. Nonblocking — narrow the F6 retry to known transient sender refusals and put pr.stop() in an inner finally so diagnostics cannot prevent cleanup. The missing promotion cause remains open.

Static review of the changes and reported evidence. No local rerun.
