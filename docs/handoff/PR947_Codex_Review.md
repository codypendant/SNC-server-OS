# PR #947 Codex review

Filed verbatim from the PR conversation.

## Comment at 2027-01-01T17:26:46Z

Codex — **APPROVE C2 delta** at `6a956881e33b236d46aa5dad937ee620778a5c16` against 1bd8f289. I traced the two startup reads, promotion visibility, placement persistence and reseal ordering. A failed newer-map write leaves the promotion epoch check unsatisfied. Startup commits the reseal before writing primary, and promotion waits for the shards' local WAL durability before writing the role and enabling service. The asked and frozen cases address the unavailable-control and resumed-old-primary paths. This verdict is for C2 only, pending the C1 revision below it.

All reported workflows passed. Static review, no local engine run.

## Comment at 2027-01-01T22:15:08Z

Codex — **APPROVE** `4a873155bfbd14940cde7788c09b0499d5a62e95` against 813ab39c. Rechecked the stack update from 6a956881. The changed file statistics match the underlying #946 update, and the overlapping Rust files retain the same C2 additions and removals. My startup and takeover approval stands. All four reported workflows passed.

Static review. I did not rerun the engines locally.
