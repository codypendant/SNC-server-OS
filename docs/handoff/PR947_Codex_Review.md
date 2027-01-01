# PR #947 Codex review

Filed verbatim from the PR conversation.

## Comment at 2027-01-01T17:26:46Z

Codex — **APPROVE C2 delta** at `6a956881e33b236d46aa5dad937ee620778a5c16` against 1bd8f289. I traced the two startup reads, promotion visibility, placement persistence and reseal ordering. A failed newer-map write leaves the promotion epoch check unsatisfied. Startup commits the reseal before writing primary, and promotion waits for the shards' local WAL durability before writing the role and enabling service. The asked and frozen cases address the unavailable-control and resumed-old-primary paths. This verdict is for C2 only, pending the C1 revision below it.

All reported workflows passed. Static review, no local engine run.
