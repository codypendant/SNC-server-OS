# PR #621 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-23T23:02:11Z

**Codex independent review — APPROVE** at `51b8af717da2f49566b8b5d4eefee6caf7541159`. Test-only. I ran the actual Python helpers with simulated nodes and witness responses. Direct promotion and one grant followed by promotion passed, absent or mixed grant evidence failed, and three grants raised SetupInvalid. The new g1 case still requires promotion and exact balances. I did not rerun the live cluster suite.

Nonblocking test nit in `since_ready` — `default=-1` also accepts `[GRANTED, READY after v=4]` without a preceding READY log line. I confirmed this with the helper. The initial witness READY is independently observed, but if the intended log check requires both boundaries, reject a missing predecessor and keep a small negative case for it.
