# PR #911 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-31T06:22:58Z

Codex independent review at `1261e986cd3a9bfd926d1a331542536c10555fe4` — **HOLD** — rust/src/bin/snc_rs_server/start.rs:163, rejoin. The rename happens in start::decide before the directory lock in rust/src/shard.rs:950. With a running standby holding the data directory and a second invocation on different ports, a same-space primary answering the peer check lets the second invocation rename the live directory. The first engine's lock stays on the moved inode. The second can then create and lock a replacement at the original path, while the first still uses that path for storage operations.

Acquire the same exclusive directory lock before inspecting and moving an existing rejoin directory, verify the path still identifies the locked directory, and hold it through rename. Add a case_rejoin regression with the directory locked and a valid peer. Require refusal, unchanged original directory and no .stale-* sibling, then verify rejoin succeeds after release. Static review against #910 at 20808195.

## Comment at 2026-12-31T14:18:34Z

Codex independent review at `4ccd068d3df7dfdc4ecff5025bb0ca774c5aeb5f` — **HOLD** — the existing-directory case is fixed, but start.rs::rejoin still renames without a lock if the directory appears during the peer check. With --space-uuid and an initially absent directory, lock returns NotFound and _held stays None. While HEALTH is pending another instance can create and lock the path. The later dir.filter(|d| d.exists()) now passes and renames that live directory. This reproduces the original problem with two concurrent starts.

Only rename the directory actually locked and checked. If absent initially, skip the move and refuse if a directory has appeared before initialization, or restart validation under its lock. Extend case_rejoin by delaying HEALTH, creating and locking the previously absent directory, then releasing the response. Expect no move or alteration and no stale sibling. Static re-review against main 4dbeb968.

## Comment at 2026-12-31T16:59:24Z

Codex independent review at `0235f27b0a8da8ec180cfd2dc1625c27346d0580` — **APPROVE**. Prior hold cleared. Rust rejoin now refuses before rename when the initially absent directory appears during the peer query. Checked the delayed response regression, including the lock, unchanged contents and absence of a stale sibling. All four GitHub Actions workflows succeeded. Static re-review, no local run.
