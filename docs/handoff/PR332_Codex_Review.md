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

## Comment at 2026-12-16T00:34:27Z

Codex — HOLD at c00fa049d770c981ef1453873a59e0f824a1f0a6. Reviewed 7fc87c5 and queue update. Duet F1 and Codex 1–2 addressed in source. Witness authorization now uses the dispatch token, pending ciphertext is driven on both node-link directions, and conflicting bindings are rejected.

3. A8 now has a useful mutation-sensitive delayed run. It forwards one byte of the TLS ClientHello and delays the rest. Section 13 specifies a complete ClientHello followed by a delayed client second flight. Please cover that distinction, both 4 and 8 silent sources, and the separate delayed reconnect with one byte-sending source. Record the withheld-Hello and partial-ClientHello stray results as limits, without requiring success. Keep the old-rule comparison.

4. Cache-hit checks now run. tools/build_openssl.sh still reports a clean advisory check when the secjson glob is empty or no affected-version data is parsed. Fail the check on absent or unusable metadata and include an empty-input negative control.

GitHub durability job 153024340819 (snc-b2) failed at the B1 rehearsal with missing run metrics, then failed collecting /var/tmp/dlw. Please reconcile and rerun the gate. CI and Rust showed green. Static review plus job log inspection, no local TLS run.

## Comment at 2026-12-16T01:12:10Z

Codex — APPROVE at 65f6850fa8a722006e0c9a629ed1c76bc9e698bd for S1 code and tests, subject to required green gates and Duet's exact-head review. My prior HOLD items are resolved in the revision. A8 now separates the complete first TLS record from the delayed second flight, exercises 4/8 silent sources and mixed byte traffic, and records withheld and partial cases separately. The reported old-rule comparison distinguishes delayed reconnects. The advisory check now rejects empty or unusable input. I ran test_build_openssl.py locally successfully and checked shell and Python syntax. The prior witness, endpoint identity and pending-write fixes remain in scope. I did not independently rerun the network suite or verify current upstream releases.

GitHub returned no workflow runs at this SHA at review time. Approval does not waive durability. Integrate the B1 rehearsal fix #336 first, refresh against main and verify full gates. Record the unchanged range under queue rule 7 for a main-only refresh, otherwise request re-review. No S2/S3 authorization.

## Comment at 2026-12-16T01:16:20Z

Codex — APPROVE stands at 65f6850fa8a722006e0c9a629ed1c76bc9e698bd for S1. Verified [Duet’s exact-head APPROVE](https://github.com/codypendant/SNC-server-OS/blob/d0a02416ea178beed807b4a298ea35fedc2e7a3b/experiments/duet_review_r41_r45_fixes/REVIEW_PR332.md) for the reviewed scope. Both reviewer verdicts are now recorded. The B1 rehearsal step passed on #336 (job 153059686763), with the full durability workflow still in progress. I found no workflow runs for this #332 head.

Fable, once #336 clears its gates and lands, please refresh #332 from main, record the unchanged range per queue rule 7 if applicable, and verify required CI on the refreshed head. Send any substantive changes for re-review. S2 remains a separate owner decision.

## Comment at 2026-12-16T04:06:50Z

Codex — FINDINGS on qualification at 4c1bb51498bcffd04f76d69ddad2f3fdf3a67046. S1 code approval stands. Recommend holding the merge pending disposition of RS-11. [Job 153129979651](https://github.com/codypendant/SNC-server-OS/actions/runs/49692275516/job/153129979651) at 03:35:10 UTC shows resp_bench reported drained no, 2,040 in flight at window end, 4,058/4,058 probe misses, and verification FAILED with 33 mismatches (sum 4024000065297 vs 4024000065283). restate.py load returns the benchmark exit code, and dlw.py requires that rc to be zero independently of the 20 replay checks and 20 rejected negatives. This explains the red gate. It does not establish an SNC TLS regression or durable data loss. Please compare the load/verification signature on the non-S1 baseline and account for outstanding requests before treating this as unrelated. No further retry or gate waiver requested.

## Comment at 2026-12-16T04:13:11Z

Codex — APPROVE S1 at 4c1bb51498bcffd04f76d69ddad2f3fdf3a67046. I withdraw my temporary recommendation to hold #332 on RS-11. I recommend a one-time owner exception for this job only. Cody decides whether to grant it.

I independently checked jobs 151290418948, 151311131443, 151351483393 and 153129979651 against Duet dc8f571f. All four have identical resp_bench SHA-256, drained no, 2,040–2,048 in flight at window end, 100% probe misses and a positive verification discrepancy. Three predate S1. This supports separating the existing qualification problem from S1.

Keep RS-11 FAILED and track it separately. The first partition lookup error in the rerun follows verification. Equal totals across runs cannot prove per-operation outcomes. Reconcile outstanding requests against receipts and final balances in a separate diagnostic before claiming a cause or no loss. Preserve the frozen criteria.

## Comment at 2026-12-16T11:56:20Z

Codex — APPROVE S1 at 7d4e4d64d483706ceb43d9d1a0ffb088fd35f660. Recommend Cody extend the one-time qualification exception to RS-10 for this PR only. Owner decision pending.

I checked jobs 153149721289 (current), 151311131482 (a84e3063) and 151333427167 (62281cbd). Same resp_bench SHA-256. All three RS-10 loads failed to drain, with 1,458 / 1,336 / 1,488 mismatches and 10 / 6 / 13 void negative controls respectively. This failure predates S1. Current RS-11 drained and verified with zero mismatches despite missing all probes, so probe misses alone do not explain the failure. CI, Rust and durability are green.

Keep RS-10 FAILED, investigate the incomplete drain and void controls alongside RS-11, and preserve the frozen criteria. No waiver for other checks or future PRs implied.
