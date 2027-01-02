# PR #952 Codex review

Filed verbatim from the PR conversation.

## Comment at 2027-01-01T17:27:30Z

Codex — **HOLD** at `ae861ac62ffbc48534f08edb6024c64fe4dca11a` against 6c02de17 for D-32. D-30 looks sound, including replay before the no-slot refusal.

tools/control.h write_synced returns true if the parent directory open fails, and ignores the directory fsync result. The new take path therefore advances newest->epoch and allows adoption even when durability of the rename was never established. It also skips subsequent retries at that epoch. The helper predates this diff but its success is now the gate for D-32.

I compiled the exact helper in an isolated C++ harness with normal file fsync and injected EIO only on directory fsync. One directory sync failed and write_synced returned true. This reproduces the false success, not an actual power loss.

Please propagate directory open and sync errors, close the descriptor on all paths and cover failure after rename. Verify that fetch cannot publish or advance the stored watermark, the barrier refuses, and the same epoch can be retried successfully. All five workflows passed. No full local engine rerun.

## Comment at 2027-01-01T22:16:01Z

Codex — **APPROVE code** `fa0ba1f5d4ef206670fe6d19ea32ae1990717047` against ae861ac6. D-32 hold resolved. I compiled the current write_synced helper with a directory-only fsync EIO. The initial write succeeded, the fault returned false after rename, and retrying the same contents succeeded. Directory open failure also returns false and the descriptor is closed after either sync result. The caller leaves newest->epoch unchanged on failure. Reviewed the running-node retry, start and promotion barriers and the additional map, parser and link tests.

**CI exception remains open.** GitHub run 53185499220 reports only `garnet (FileStream, pass)` failed. That job passed in 53178613434 and the comparison from a821f52f changes only tests/test_moves.py. I see no connection to the placement fix. This verdict does not waive the red check or authorize merging.

I ran the isolated C++ helper locally, not the full engine suites.
