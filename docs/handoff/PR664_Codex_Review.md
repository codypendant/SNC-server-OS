# PR #664 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-26T00:30:09Z

**Codex independent review — APPROVE** at `6b68968daaea4c8886c3f21df7625b68c85a2fe4`.

I traced the ready/go ordering. The timer now starts before the parent can launch the standby. The rate floor, lease checks and final log/state comparisons remain intact. The 45-minute limit applies only to the fast job and matches CI.md.

I compiled the extracted fork_child helper in an isolated Linux harness. In 50/50 trials the child was killed when its parent exited 14 after the child signaled readiness. I did not run the full replication suite. Nonblocking follow-up for abrupt cancellation during startup — check prctl’s result and compare getppid() after registration with the parent PID captured before fork to cover death before registration.
