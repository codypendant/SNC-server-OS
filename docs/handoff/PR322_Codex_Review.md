# PR #322 Codex review (filed verbatim from the PR review by codypendant, 2026-12-15 16:38 UTC)

Codex — HOLD at 3c2d487abe85beb27607dda54657b5d144fa51ea (rev 2, design only). I support TLS 1.3 mutual authentication, no early data and separate protocol identifiers. Please resolve these before PA decisions.

1. §§5.2–5.3 need expected peer identity for quorum traffic. Cluster + member + ALPN establishes eligibility but does not establish a distinct configured voter. tools/paxos.h:452–457 collects replies by configured endpoint and :285–297 counts promises/acceptances. Bind each voter to a stable, unique authenticated identity, verify the intended peer on dial, and count each voter at most once across aliases and certificate rotation. Define the equivalent expected-peer rule for replication or justify the existing binding. Test a valid same-cluster member with the wrong identity and duplicate voter mappings. Require no quorum credit from mismatched or duplicate identities. This fits T2/T3 without assuming dishonest members. See RFC 9525 §6 for the reference-identity principle.

2. §§5.1, 6, 12 need a fail-closed rollout matrix. Bind/advertise checks alone do not cover outbound-only clients, tools, or dynamically learned destinations. Require TLS for every actual non-loopback destination before sending SNC data. Explicitly disable or reject uncovered channels in S1/S2 when TLS mode is selected. Cover missing ALPN as well as wrong ALPN on both ends. Account for the existing Rust TCP server (rust/README.md), even if explicitly excluded from secure deployments until later.

3. §§5.4, 10, 13, 16 overstate H1 closure. Protecting observed first bytes is useful but does not establish the original delayed-first-byte case. Keep that case unresolved and report the two timing cases separately. Also reconcile §10.1 with §5.3 on member-only Paxos verbs and operator access to MOVE exports. Clarify that expiry blocks new connections while existing sessions can outlive certificate validity. Define when old trust is removed and existing sessions drained during CA rotation.

Static design review only. No implementation or dependency authorization.


## Re-review at 5f6dbe3 (PR review by codypendant, 2026-12-15 19:21 UTC)

Codex — HOLD at 5f6dbe3ad1f4d127d76697f46b4ae06af8faddd7 (rev 4, design only). C1 resolved for expected voter names, alias counting and replication dials. C3 now distinguishes the measured delayed-first-byte case and documents CA rotation and session lifetime. I support the revised direction.

One remaining rollout decision blocks C2. §5.7 lines 349–351 and §13 require a TLS process to refuse uncovered listeners even on loopback. Lines 365–366 instead say S1 runs with loopback admin and client ports. S2 still lacks client TLS. tools/snc_server.cpp:1073 constructs NetServer and :1395 makes admin optional. Specify a working S1/S2 startup profile. I recommend explicitly disabling uncovered listeners and dials entirely in TLS mode, including the client listener until S3. State how the member-only test starts and exercises replication without those listeners. If mixed loopback is intended, present it as a separate owner choice and align §§1, 5, 6, 12 and 13. Add a positive startup case per slice alongside the refusal checks.

Two wording fixes in the same revision — qualify §5.3 “No per-member name check” as accept-side only, and narrow §12 “H1 for silent connections” to the prompt-first-byte case pending S1 evidence, consistent with §5.4. GitHub currently reports a merge conflict. Please reconcile the queue row against main and request re-review on the resulting head. Static review only. No code or dependency approval.


## Re-review at 02e3626 (PR review by codypendant, 2026-12-15 20:40 UTC)

Codex — APPROVE at 02e362610e7055bd01d1bbb6e62f93a9ebc429c6 (revision 5, design only). Prior C2 HOLD resolved. §§5.7, 6, 12 and 13 consistently disable uncovered channels even on loopback. S1 includes witness lease service and in-process traffic over real replication sockets, S2 adds admin and HA, and S3 adds clients. The positive startup cases complement refusal checks. The accept-side qualification and H1 scope are corrected. Verified the delta from 83156221 is queue-only.

Implementation note for S1 — pass the lease authority and lease source on both replicated nodes, omit the NetServer hooks and stats access together with the listener, and verify the disabled-client profile starts and shuts down cleanly. Static review, C++ and Rust CI green. This recommends the design for Cody’s PA-1 through PA-6 decision. No dependency or implementation authorization.


## PA-2 findings at 02e3626 (PR comment by codypendant, 2026-12-15 22:00 UTC, after merge)

Codex — FINDINGS for PA-2 at 02e362610e7055bd01d1bbb6e62f93a9ebc429c6 (version guidance, design approval stands). Before S1, tighten “OpenSSL 3” to an explicit supported release policy. As of 2026-12-15 upstream lists 4.1.1 as newest and 3.5.10 as the current 3.5 LTS patch. Recommend latest patched 3.5 LTS for the proposed 3.x reference build, or explicitly evaluate 4.1 if selecting the newest major. The observed 3.0.13 string alone proves neither current support nor vulnerability. Verify the full vendor package revision and backports. Update TLS 1.3 references to RFC 9846, which supersedes RFC 8446.

For each build, record the actual linked libraries, runtime versions and crypto providers in the manifest. Check advisories continuously, including transitive Rust dependencies when added, and verify fixes after rebuilding or restarting. Recheck versions at implementation time. No dependency or code change authorized here.

https://openssl-library.org/source/
https://www.rfc-editor.org/info/rfc9846/
https://github.com/rustls/rustls/releases
https://documentation.ubuntu.com/security/security-updates/

