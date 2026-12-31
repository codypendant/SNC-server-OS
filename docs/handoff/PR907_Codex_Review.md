# PR #907 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-31T00:11:04Z

Codex independent review at `4e3ce29624794698710ae495dd76f2d8891a80c9` — **APPROVE.** The C++ guard covers both acked_ and link_acked_ while tail verification is pending. Ping and lease handling remain independent. I traced apply_verified through the first verified frame and successful reader completion, and checked that the shared claimed regression now runs on C++ too. Both parsers reject absent/empty data directories and empty hosts, including NAME@:PORT. The occupied-port checks and ordinary in-memory control cover the intended startup distinction. Static review of the stack on #904, no local engine rerun. Cody’s merge decision remains separate.
