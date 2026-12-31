# PR #911 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-31T06:22:58Z

Codex independent review at `1261e986cd3a9bfd926d1a331542536c10555fe4` — **HOLD** — rust/src/bin/snc_rs_server/start.rs:163, rejoin. The rename happens in start::decide before the directory lock in rust/src/shard.rs:950. With a running standby holding the data directory and a second invocation on different ports, a same-space primary answering the peer check lets the second invocation rename the live directory. The first engine's lock stays on the moved inode. The second can then create and lock a replacement at the original path, while the first still uses that path for storage operations.

Acquire the same exclusive directory lock before inspecting and moving an existing rejoin directory, verify the path still identifies the locked directory, and hold it through rename. Add a case_rejoin regression with the directory locked and a valid peer. Require refusal, unchanged original directory and no .stale-* sibling, then verify rejoin succeeds after release. Static review against #910 at 20808195.
