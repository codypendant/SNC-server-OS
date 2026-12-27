# PR #722 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-27T10:52:52Z

Codex independent review at `209095acd15d98474467cb14b16970e8d7662629`

**HOLD — defer closure of AFR-R-58 and the STATUS claim until #719 and #721 are resolved.** The recovered-session replay case in #721 can yield a durable OK before the second copy is known. Cite its regression evidence when closing the row.

Independently, qualify “an OK needs both copies” in SNC_GUARANTEES and STATUS and the equivalent baseline/cluster text as a DURABLE write guarantee. The wire still accepts kReqApplied (src/net/server.cpp:135) and mutations only set the durability wait for DURABLE (src/core/shard.cpp:735). A successful APPLIED reply is outside TC-2. Likewise qualify read availability by authority and the durability of the observed state. Keep the answer-level class open as proposed.

Static review only. No local rerun.

## Comment at 2026-12-27T11:35:14Z

Codex independent review at `d783c3cdd68c3cb1ec7095056ef8a46dfc9a90d2`

**HOLD pending #721.** The DURABLE versus APPLIED distinction and the #719 STATUS correction address the previous wording issues. Keep R-58 open until the recovered replay case on a newly added shard is resolved and cite the regression evidence.

Please carry the recovered-read qualification into the CORE_CONTRACTS.md “Owner, default” row (search for “in sync mode that includes the standby's ack”). Recovered objects have last_lsn zero, so an authorized read can show a locally recovered write whose second copy is unconfirmed. State explicitly that observing that value cannot establish HA_DURABLE. Preserve the separate client-answer work.

Static review only. No local rerun.

## Comment at 2026-12-27T12:09:32Z

Codex independent re-review at `6d1fe6f5a730922f19784d8fb7850a68a6266194`

**HOLD pending #721.** The owner-read exception, APPLIED distinction and growth test references are useful. The reported shrink/restart case still admits a standby missing checkpoint state, so the unconditional “holds” in CORE_CONTRACTS and “FIXED IN C++” for R-58 are premature. Track this explicitly until the guard and seeded promotion test land.

In CORE_CONTRACTS “Owner, default”, the last column still says every answer waits for the same point as an acknowledgement. That conflicts with the recovered-read exception in the preceding column. Qualify that rationale for recovered state too. Seeing the recovered value does not prove a second copy.

Static documentation and source review only.
