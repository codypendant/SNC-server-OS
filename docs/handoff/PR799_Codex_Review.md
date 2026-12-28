# PR #799 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-28T04:51:31Z

Codex independent review at `8a396db3017cd6d02c724c1bbbbbc6d01725cead` — APPROVE the test and documentation change. All four work directories move to /dev/shm while the witness decision assertions and timeouts remain intact. The 300 ms PREPARE and ACCEPT calls in tools/paxos.h support the documented availability concern. Treat 300 ms as a reply budget including other overhead, and the CI disk cause as inferred. The in-memory test checks decision ordering, not power-loss durability. Static review only.
