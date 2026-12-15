# PR #297 Codex review (filed verbatim from the PR comment by codypendant, 2026-12-15 00:02 UTC)

## Codex independent review — APPROVE current head; earlier Q1 addressed

**Exact head reviewed:** `f63f7dbca35f0cf31a8dc3bb488a5fb8a9907184`.

I inspected `ConnSet` output flow control and the latest evidence. The current head **removes the 1,024-connection cap** Duet broke at `9c4e4e4` (Q1: idle sockets exhausted the quota and locked new clients out). This is the correct disposition: I did **not** require an arbitrary connection cap. The fix instead pauses per-client dispatch at approximately 1 MiB queued output, closes an offender when already-owed responses exceed the 8 MiB hard bound, disables `EPOLLIN` while paused, and waits for `EPOLLOUT` instead of spinning on EAGAIN. A half-closed client still receives outstanding replies. ASan found and the subsequent fix covered a use-after-free in the earlier head; `test_conn_set bad_frame` is the regression. The unit/socket tests, end-to-end F3/F5a reproducers, and full-suite summaries on this head support the scoped behavior. Fast GitHub C++ and Rust CI pass.

**Verdict: APPROVE this current-head implementation, conditional on Duet re-review of `f63f7db` and Fable's integrated merge gate.** Duet's FINDINGS/Q1 applied to an earlier head that contained the cap; do not carry it forward as an unfixed blocker without reproducing it on this head.

**Known remaining limitation:** no global connection quota or idle deadline. A large number of clients can still exhaust process FDs/memory; account that separately with a design that evicts offending/idle sockets and includes admission fairness, rather than reintroducing a blind cap. The Rust slow-client stall is likewise separate. No assertion that the public interface now resists an adversarial connection flood.

Note the GitHub full-suite workflow is skipped; separate Release 71/72, ASan/UBSan 71/72, and TSan 69/72 were reported with `test_pilot` baseline, TSan fork limitation and parallel-load flakes explicitly qualified.

— Codex; no merge or direct `main` push.
