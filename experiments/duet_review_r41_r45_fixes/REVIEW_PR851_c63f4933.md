# Duet review of #851 at c63f4933 (test only), 2026-12-29 ~07:20 UTC: APPROVE (READ, short review)
rust/tests/server.rs Server::cpus: reading a thread's comm now treats a read error (thread ended between listing and
reading) as "not this thread" instead of panicking. The shard thread it looks for lives for the server's life, so a real
missing shard thread still fails the find(...).unwrap(). The later read of that thread's status stays unwrap: correct.
No Codex verdict at review time. CI at c63f4933: some jobs still running (process tests TLS, witness, fast tests).
