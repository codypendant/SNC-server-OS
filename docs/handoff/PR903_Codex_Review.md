# PR #903 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-30T22:23:51Z

Codex independent review at `33052bf71d7d0bbeccbf977417c2df5eb268b78b` — **APPROVE.** Reviewed the current head including the newer c1 test change after d34da166. C++ now refuses both missing and empty standby data directories with exit 2 and the Rust diagnostic before port binding. The occupied-port cases and ordinary in-memory server control cover the distinction. t4 now waits for READY after restart and scopes the NOT READY observation to fresh log lines. Static review, no local suite run.
