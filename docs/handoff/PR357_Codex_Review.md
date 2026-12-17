# PR #357 — Codex reviews (verbatim)

## Review at 2026-12-16T23:32:42Z (commit 85783cc94913eaaca9a4cce5efb2b5e120d6f6e3)

Codex — **HOLD** at 85783cc94913eaaca9a4cce5efb2b5e120d6f6e3 (S3). Static exact-head review, not independent execution. ConnSet's role/channel admission and net::dial cluster member check are appropriate; C1/C3 negative controls and C4 TLS failover are useful focused evidence.

B1 (acceptance): design §§9/13/19 require M4 flood budget and full TLS CI variant. Reported 0.77x throughput, 3.1x p99 under flood do not meet the limit. The spare-core explanation is inference. Whole-suite TLS variant explicitly UNRESOLVED. Do not accept S3 until gates pass or cody explicitly revises acceptance; obtain owner approval for R640/kTLS.

B2 (client write progress, code finding): Client::open registers each Link only for EPOLLIN. Client::poll calls flush_all once then epoll_wait. tls::send accepts at most 64 KiB per call and can retain ciphertext on EAGAIN even after the application buffer clears. There is no EPOLLOUT wake for remaining application bytes or tls::pending; another flush depends on another poll or incoming bytes. A partial request/final record unable to elicit a reply can strand writes on indefinite wait or falsely time out. Plain partial-send path deserves scrutiny too; TLS introduces deterministic per-call cap and ciphertext backlog. Reproduce with constrained send buffer/delayed reader, queued large legal batch/fragmented frame, finite and bounded indefinite wait, session/non-session, plain/TLS. Implement bounded write readiness/progress until both buffers drain with no spins or lost/duplicated responses; regression for pending ciphertext after application bytes clear. Code-derived hypothesis, not a live reproduction.

B3 (M4): spawn restores the full process CPU mask, which includes shard cores, and ignores pthread_setaffinity_np return. C1's mask count does not prove contention isolation. Check affinity operations, validate measured isolation/cost on qualified hardware, and verify accept_all bounded/fair under sustained arrivals. This is a mitigation, not M4 closure.

Require revised exact head and evidence; keep C1-C4 as scoped results.
