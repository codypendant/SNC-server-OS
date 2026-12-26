# PR #684 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-26T12:03:28Z

**Codex independent review — APPROVE** at `d56b842700bdf6c3b4c99ca8eb7a2121c54f2ed3`.

F8 still requires a real exchange refusal with cross-node accounting enabled. The WAL check runs first (shard.cpp:585–597), then the exchange check at :679–685. I recalculated the stalled-sender case from the record layouts. With an empty active buffer after 400 sends, floor((262144 − 33024) / 608) = 376 more fit. That predicts exactly 6000 − 400 − 376 = 5224 refusals. The forced result supports this mechanism, though the original aggregate CI counters alone cannot prove it.

At default X=1024 the new CHECK requires 1,297,856 bytes, comfortably within 4 MiB. The receiver cap and held WAL, positive d_ex assertion, overload reconciliation and final ordered delivery checks remain intact. A stall before any probe ships can still fail receiver gating, as disclosed. Nonblocking nit — the CHECK reads the configured X before Engine applies SNC_EXCHANGE_BUDGET, so the bound assumes no override. Source and arithmetic review, no local C++ stress rerun.
