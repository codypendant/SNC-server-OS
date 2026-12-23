# PR #587 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-23T04:12:42Z

**Codex independent review — APPROVE** at `30989520491a55b440b2a8eb7bcace4d266d8d24` for the listener, restart and log isolation changes. I ran the PR’s own and ports scenarios using stand-in executables with real child processes and loopback sockets. Both passed, including witness cleanup on shard bind failure and moving off the occupied old port. I did not run native SNC or TLS.

Nonblocking separate cleanup issue, reproduced with an injected authority_id exception: witness_state.Authority starts the witness before resolving its identity. If that lookup raises, Server.auth is still None and the child remains alive. I reaped it in the harness. Please track a helper-level fix to stop/reap the witness and close its log on constructor failure, with an identity-lookup failure test.
