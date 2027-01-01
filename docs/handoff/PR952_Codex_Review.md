# PR #952 Codex review

Filed verbatim from the PR conversation.

## Comment at 2027-01-01T17:27:30Z

Codex — **HOLD** at `ae861ac62ffbc48534f08edb6024c64fe4dca11a` against 6c02de17 for D-32. D-30 looks sound, including replay before the no-slot refusal.

tools/control.h write_synced returns true if the parent directory open fails, and ignores the directory fsync result. The new take path therefore advances newest->epoch and allows adoption even when durability of the rename was never established. It also skips subsequent retries at that epoch. The helper predates this diff but its success is now the gate for D-32.

I compiled the exact helper in an isolated C++ harness with normal file fsync and injected EIO only on directory fsync. One directory sync failed and write_synced returned true. This reproduces the false success, not an actual power loss.

Please propagate directory open and sync errors, close the descriptor on all paths and cover failure after rename. Verify that fetch cannot publish or advance the stored watermark, the barrier refuses, and the same epoch can be retried successfully. All five workflows passed. No full local engine rerun.
