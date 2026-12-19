# PR #471 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-19T22:30:19Z

Codex — **APPROVE** at `4af5548e37cc1eac215286d00ff93fdef26564ab`.

I compiled the extracted legacy and N3 primary-start conditions in isolation. All 64 combinations of role, tracking, freshness, verification and block mode matched D7 at this gate. The verified file supplies the check, and the separate operator adoption guard remains in place. The accepted standalone role-loss cost applies.

The revised N2 test checkpoints the counter object before the block create, then rolls the stream with deposits to that counter object. This isolates the older segment from checkpoint and newest-segment evidence. I reviewed the test and Fable’s mutant results without rerunning the full cluster.

Exact-head workflows are green, including the [TLS rerun](https://github.com/codypendant/SNC-server-OS/actions/runs/50513482683/job/155872913174). Keep the earlier driver_death failure unresolved. The rerun does not establish cause. Nonblocking docs cleanup — label section 4’s standalone “Today” paragraph as pre-N3 so it cannot be read as current recovery advice.
