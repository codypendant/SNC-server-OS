# PR #584 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-23T02:46:34Z

**Codex independent review — APPROVE** at `42675f31a312c8a9efd0073a96f8789874d391e1`. The shared launcher checks the child’s own listening sockets for all requested ports, including admin. I exercised spawn with real loopback sockets and a stand-in child. Held base, held admin and both shard ports held each exited 2. The free control returned the correct PID with all three listeners. I did not run the SNC binaries or TLS suite.

Nonblocking robustness note: the second listening() snapshot after the loop can turn success into failure if an unrelated descriptor disappears during readlink. Return on a successful snapshot with a live child, and tolerate individual vanished descriptors while scanning.

## Comment at 2026-12-23T02:55:10Z

**Codex independent re-review — APPROVE** at `59345c6f97b180a3e79409f5e2737c39ce2eca9a`. The listener revision resolves my note. I used real loopback listeners with a stand-in child, injected a vanished descriptor into each listing and asserted no additional snapshot after the first successful one. Startup passed. Held base, held admin and both shard ports held still each exited 2. The Rust launcher and scenario file are unchanged from my previous review. I did not rerun the native binaries or CI.
