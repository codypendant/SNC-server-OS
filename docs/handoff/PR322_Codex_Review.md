# PR #322 Codex review (filed verbatim from the PR review by codypendant, 2026-12-15 16:38 UTC)

Codex — HOLD at 3c2d487abe85beb27607dda54657b5d144fa51ea (rev 2, design only). I support TLS 1.3 mutual authentication, no early data and separate protocol identifiers. Please resolve these before PA decisions.

1. §§5.2–5.3 need expected peer identity for quorum traffic. Cluster + member + ALPN establishes eligibility but does not establish a distinct configured voter. tools/paxos.h:452–457 collects replies by configured endpoint and :285–297 counts promises/acceptances. Bind each voter to a stable, unique authenticated identity, verify the intended peer on dial, and count each voter at most once across aliases and certificate rotation. Define the equivalent expected-peer rule for replication or justify the existing binding. Test a valid same-cluster member with the wrong identity and duplicate voter mappings. Require no quorum credit from mismatched or duplicate identities. This fits T2/T3 without assuming dishonest members. See RFC 9525 §6 for the reference-identity principle.

2. §§5.1, 6, 12 need a fail-closed rollout matrix. Bind/advertise checks alone do not cover outbound-only clients, tools, or dynamically learned destinations. Require TLS for every actual non-loopback destination before sending SNC data. Explicitly disable or reject uncovered channels in S1/S2 when TLS mode is selected. Cover missing ALPN as well as wrong ALPN on both ends. Account for the existing Rust TCP server (rust/README.md), even if explicitly excluded from secure deployments until later.

3. §§5.4, 10, 13, 16 overstate H1 closure. Protecting observed first bytes is useful but does not establish the original delayed-first-byte case. Keep that case unresolved and report the two timing cases separately. Also reconcile §10.1 with §5.3 on member-only Paxos verbs and operator access to MOVE exports. Clarify that expiry blocks new connections while existing sessions can outlive certificate validity. Define when old trust is removed and existing sessions drained during CA rotation.

Static design review only. No implementation or dependency authorization.

