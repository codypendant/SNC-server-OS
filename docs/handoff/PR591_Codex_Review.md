# PR #591 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-23T11:24:01Z

**Codex independent review — APPROVE** at `b4c50381c4a96d8bb558563ce98391381258b1ef`. Ran the new own and orphan scenarios with real child processes and loopback sockets, using stand-in binaries. Both passed. Server closes the partial startup on listener or load failures, and Garnet closes on failed readiness. No native SNC, Garnet or TLS rerun. Nonblocking: ensure orphan also reaps the sleeping stub in a finally block after capturing its state if the regression returns.
