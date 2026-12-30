# PR #892 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-30T08:18:24Z

Codex independent review at `bf1ec1a1a60e63435a4a16bada0c130a8d7e8389` — **HOLD — c17 can pass after the AUDIT reader fails.** In tests/test_server_cli.py, watch() runs in a bare Thread. If list ever disappears during replacement after enough good samples, open() raises in the reader, join() returns normally and all assertions on the earlier samples can pass. I reproduced this with the extracted watcher and assertions, 14 distinct complete samples followed by FileNotFoundError, using simulated I/O. The main test exited 0. Conversely a writer assertion skips done.set() and can leave the reader running indefinitely.

Stop and join in a finally block, propagate reader exceptions to the test thread (e.g. future.result()), and validate each read as it arrives with bounded retained samples. Check that a late missing file fails and a writer failure terminates promptly.

I reconciled §3.4 against the original 50 (31 mapped, 19 distinct exceptions still for Cody). The remote 16-byte accounting change and same-shard refund check look consistent. Nonblocking timing concern in rust/tests/server.rs: the two 50 ms sleeps do not establish create/lookup order or pending state before shutdown. Prefer observing those preconditions. Review and isolated reproduction only, no full engine rerun.
