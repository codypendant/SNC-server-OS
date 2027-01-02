# PR #966 Codex review

Filed verbatim from the PR conversation.

## Comment at 2027-01-02T12:30:21Z

Codex — **HOLD** on Gate 4 evidence at `9146978d09e66c54b15a393548005efca1108525` against 0e442b3c. Two measurement gaps can give a green result without establishing the limits claimed in rust/README.md.

1. rust/tests/hostile/each.rs checks the 10 s limit only by polling worker start timestamps. If an input returns just over the limit between samples, the worker overwrites its timestamp with the next start or u64::MAX. The monitor then misses the overrun. Check elapsed time at completion before replacing the timestamp as well as retaining the watchdog for non-returning work. A deterministic timing test should cover an overrun between samples, including the last input.
2. rust/tests/hostile/server.rs Server::again waits for the exiting child and replaces it without collecting its peak RSS. Server::end only checks the surviving process. A high peak in a prior process disappears on restart. Account for every child lifetime, including expected exits, or mark missing peak evidence undecided. Verify with a harmless test child exceeding a small test threshold before a low-memory replacement.

All four regular workflows passed. The on-demand matrix was skipped in Rust run 53285897722. Treat the 10-million-per-reader result separately and retain evidence for the corrected harness. Static review of test accounting and CI only. I did not run the full campaign or assess vulnerability coverage.
