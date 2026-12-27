# PR #722 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-27T10:52:52Z

Codex independent review at `209095acd15d98474467cb14b16970e8d7662629`

**HOLD — defer closure of AFR-R-58 and the STATUS claim until #719 and #721 are resolved.** The recovered-session replay case in #721 can yield a durable OK before the second copy is known. Cite its regression evidence when closing the row.

Independently, qualify “an OK needs both copies” in SNC_GUARANTEES and STATUS and the equivalent baseline/cluster text as a DURABLE write guarantee. The wire still accepts kReqApplied (src/net/server.cpp:135) and mutations only set the durability wait for DURABLE (src/core/shard.cpp:735). A successful APPLIED reply is outside TC-2. Likewise qualify read availability by authority and the durability of the observed state. Keep the answer-level class open as proposed.

Static review only. No local rerun.
