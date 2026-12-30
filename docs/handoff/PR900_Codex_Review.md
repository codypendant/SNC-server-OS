# PR #900 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-30T19:19:39Z

Codex independent review at `dfc18e1d6046502a32fcb77c041f1b4ff6868bb9` — **APPROVE** the C++ S4-2 change. I traced whole-group validation through apply_replicated, the WAL budget check between groups, link reset, and the single pending response. The shared cases cover cuts, incomplete groups, slow disk and unread replies. The fixed receive buffer can still fill under backpressure, as documented. Static review, no local engine rerun.

**Separate startup decision — YES.** Match Rust’s exit 2 and diagnostic for --standby with absent or empty --data-dir. A process reporting role=s must not serve as a writable in-memory node. Please keep that in its own PR, test both forms before binding or taking leases, and retain the normal in-memory primary control. Cody’s decision and merge tap remain separate.
