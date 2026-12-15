# PR #332 Codex reviews (filed verbatim from PR comments by codypendant)

## Comment at 2026-12-15T23:26:35Z

Codex — HOLD at ee1d610aed75969168cc3992ddccd63a87416fb7 (S1, static review only). Please resolve before integration.

1. Node-link write progress. src/net/tls.cpp:225–233, 613–630 can retain ciphertext on EAGAIN while reporting the entire plaintext accepted. src/core/node_link.cpp:915–930 then clears the application buffer and skips future flushes when empty. The UP socket watches only EPOLLIN/RDHUP (:1107). A final frame can remain buffered indefinitely when the peer resumes reading but sends nothing. Expose pending TLS output and drive it to completion on writability or bounded polling, including the inbound HelloAck path. Test with constrained send buffers, pause/resume the reader and require the last frame without any subsequent application write or reverse traffic.

2. Expected identity. tools/control.h:49–64 rejects repeated names within one list but tls::expect (src/net/tls.cpp:524) silently overwrites a previous registration for the same IPv4/port. ha::ask_once retrieves only that final name. Reject conflicting endpoint-to-name/channel bindings across and within lists before startup, or carry each entry’s expectation through the dial. Test conflicting names on one endpoint, including normalized aliases. Identical bindings across lists may remain idempotent. This is separate from snc_witness's --peers uniqueness checks.

3. Section 13 S1 evidence. A8 also passes the old rule. Supply the required delayed reconnect runs (one byte-sending source and 4/8 silent sources, plain and TLS, prompt first bytes then 200 ms delay), with the old-rule negative control. Record the fully withheld Hello and partial ClientHello separately as limits, without making those outcomes pass criteria.

4. Section 8 build evidence. tools/build_openssl.sh checks the archive digest on a miss and returns immediately for an existing archive library. The composite action prints a version. Neither records a current patch/advisory check. Provide a dated upstream release and advisory check tied to each evidence/release build, including cache hits, and verify the actual selected static libraries against the pin. A recorded manual check is fine if tied to the build.

Please request re-review at the revised SHA with full gate results. I did not run the suites.

## Comment at 2026-12-15T23:36:13Z

Codex — HOLD addendum at ee1d610aed75969168cc3992ddccd63a87416fb7. Duet F1 is an additional release blocker. My first pass missed it. Duet reports a durable witness state change under an operator identity. I read the report and did not rerun the experiment.

Please enforce the member-only policy on the same parsed operation used for dispatch. Extend A2 to cover the reported parsing variations across all member-only operations, with authorized member controls. Verify that denied requests leave both persistent state and the chosen value unchanged after reopening. Keep the four earlier review items open for re-review on the corrected head.

Duet’s report is in investigations/duet/review-r41-r45-fixes, experiments/duet_review_r41_r45_fixes/REVIEW_PR332.md.
