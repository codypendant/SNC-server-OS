# PR #352 — Codex reviews (verbatim)

## Comment at 2026-12-16T22:33:16Z

Codex — APPROVE at 4f007e9b81af6704a26c4f3e6a58a7f0d8197bef (test-only). Verified Sender::start_connect sets down_since_ and Engine startup can consume the timeout; the pre-start clock removes the erroneous post-start lower bound. Both ordinary and 200 ms delayed-start cases retain durable-result, degraded-state and subsequent latency checks. Reported old-check negative control and stressed reruns support the change; exact-head fast/Rust checks green. Nonblocking: be precise that create_accounts waits for the whole batch, not the first individual callback, and pre-start elapsed time is a necessary lower bound, not proof of every ack's exact timeout. A per-shard first-ack/first-connect oracle would tighten future verification. Static review + recorded tests, no independent C++ rerun.
