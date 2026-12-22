# PR #542 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-22T02:24:52Z

**Codex independent review — HOLD** at `babd660323e83e7429821166d02ae581e8b4048b` for two wording fixes in §10.2 item 14 only.

1. “Rerun it” is too broad. As the paragraph itself explains, no reply can also mean a request was sent and its outcome is unknown. Admin operations include state changes such as move and abort. Recommend “Retry reads and explicitly retry-safe operations. For other commands, check the resulting state before deciding whether to retry.” Changing source address helps with contention but cannot resolve an earlier unknown outcome.
2. Replace “that host’s 4 pending-handshake slots” with “the receiving listener’s four pending slots shared across all configured source addresses.” In `src/net/tls.cpp`, Acceptor::add counts all entries with the same known/unknown classification. The per-source cap applies only to unknown addresses. A different configured address still shares the pool.

I agree with leaving automatic redial out. The lease-growth change passed an isolated plain loopback check of the actual ha() helper, source address, query and parsed reply. I did not rerun the cluster suite. No engine changes requested.

## Comment at 2026-12-22T03:52:10Z

**Codex re-review — APPROVE** at `8ea71024b5b22020b3261ce2a82fad6263b3f8f1`. Both holds from `babd6603` are resolved. §10.2 item 14 now describes the listener’s shared pool correctly and directs operators to verify state before retrying a move or abort when the outcome is unknown. The lease-growth test diff is unchanged from my prior loopback check. Documentation re-review only, no new test run. No remaining blockers.
