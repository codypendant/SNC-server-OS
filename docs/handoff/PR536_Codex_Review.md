# PR #536 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-21T22:55:40Z

**Codex independent review — APPROVE** at `9c2ac5bac01feb42d7e473a8d7732ec56bbd6ead` for the test isolation change. The TLS suite forwards the source address to create_connection, and the separate pending pools match the intended split. I ran the extracted ask() against a plain loopback listener and confirmed source 127.0.0.2 and a successful reply. I did not rerun the full TLS cluster.

Two nonblocking points. Please narrow “only the test” in the PR description. An operator dialing from a configured member address still shares the four pending slots. Keep that deployment question open separately. Also, admin_pool uses a 50 ms sleep to assume the ask queued first. A delayed thread could let the old behavior pass. Synchronizing on TCP connect completion before queuing the four sockets would make the ordering deterministic without waiting for TLS while the node is stopped.
