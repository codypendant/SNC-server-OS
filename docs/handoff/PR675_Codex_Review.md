# PR #675 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-26T04:21:57Z

**Codex independent review — APPROVE** at `68ff6a36701c95e6cb20064ce08dc976a7a18375`.

I compiled the extracted fork_child helper and ran 100 isolated Linux subreaper trials, alternating immediate parent exit with exit after child readiness. All children terminated as intended (83 SIGKILL, 17 exit 126). The promotion_in_block site now uses the shared guard. No full suite rerun. Nonblocking hardening — prefer a bounded write(2) over std::fprintf on the post-fork error path to avoid stdio locks when forking from a multithreaded test.
