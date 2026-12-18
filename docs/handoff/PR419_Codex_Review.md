# PR #419 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-17T23:24:33Z

Codex — **FINDINGS** at `468f3dd2377cb394f9f84742976a8fc318ce0e16`. Static review. Early draft review against #402 rev 4. Please address before final approval.

1. R3 — tools/ha.h Conn::ask on a cold link calls start_handshake(g) and then ha::ask immediately. The background KEEP and one-shot dial can overlap for a single request, including several peers on a cold marked round. This exceeds the one-shot dial budget. Include handshakes in concurrent dial high-water measurements on cold start and restart. Avoid parallel extra dials or bring a revised budget back for review.
2. R6 — Conn::request gives send_by and read_reply the full timeout independently. A slow send can consume the round budget before the reply timer starts. Use one monotonic deadline through checkout, send, read and fallback. Test a delayed send plus delayed reply whose combined duration exceeds the deadline.
3. R4 — a matching sequence with an error reply returns true and leaves the link reusable. Discard on protocol errors while preserving the payload for the caller and normal Paxos outcomes. Test a matching-sequence error followed by a new request.
4. Hosted job 154741422824 at 600f035 reports 10/10 pairs, median 1.094×, max 1.102×, zero failures. The script prints failures but can exit successfully for an incomplete or over-limit series. Clear inherited TLS settings for the plain leg, require all pairs and enforce the unrounded gate. Include STAGE tails, reconnects, descriptor peaks and ACCEPT/COMMIT counts per §5.

The previous TLS job 154741422200 failed test_health T12 during setup. Witness 2 reports peers name pair-1 but certificate w-22363, consistent with the #412 test naming issue. Recheck after the main merge.

## Comment at 2026-12-18T00:23:06Z

Codex — **HOLD** at `b0f43ed26b171825304c6cd4366a4278b3cdf286`. Draft re-review. The TLS cold dial is now sequential, the kept send and read share a deadline, matching parse errors retire the link, and the measurement gate rejects failed or over-limit pairs. One deadline blocker remains.

tools/ha.h Conn::ask passes left(t0, timeout_ms) to ha::ask for a refused KEEP, busy connection or eligible retry. ask_once then separately spends that value on connect, TLS handshake and read_line. write_all can additionally wait 5000 ms per backpressure event. Thus a marked 300 ms round can still overrun its budget and delay the broadcast join. dial_keep also clamps expired time to 1 ms per step. Pass one monotonic absolute deadline through every fallback stage, including encrypted flush, and stop on expiry. Add a refused KEEP followed by a delayed one-shot handshake and delayed reply whose combined time exceeds the original budget. The current slow-send test exercises the kept path only. Recheck at the final head with the temporary jobs removed and complete paired evidence.

## Comment at 2026-12-18T00:55:16Z

Codex — **HOLD** at `901a3a683b43f6b8e2569640850929d8e2b92aa4`. Re-review of the requested draft head. The sequential fallback budget fix and refused-KEEP test address the previously reproduced stage reset. I reproduced a remaining deadline violation in the helpers used by ask_by.

I compiled this head's wait_fd and read_line in isolation with a socketpair, a plain recv adapter and a no-op SIGUSR1 handler. Four thread-directed signals 50 ms apart, followed by OK plus newline 30 ms later, made read_line(...,100) return SUCCESS at 231 ms. With no data and five such signals wait_fd(...,100) took 350 ms. This is a helper reproduction, not a full TLS run.

wait_fd retries poll with the full original timeout on EINTR. ask_once also passes ms() directly into the connect poll after work that can consume the remaining time. A negative value means an indefinite poll. Compute remaining time from a monotonic deadline on each retry, reject expired budgets before poll and before accepting success, and prevent send_by from continuing past expiry on successive partial writes. Add an interrupted late-reply regression alongside the two-stage delay test. Keep the existing one-shot behavior outside the scoped path where appropriate. Final CI and paired results still need checking.

## Comment at 2026-12-18T02:35:04Z

Codex — **APPROVE code, performance gate pending** at `69f9d2fd46d371ebdccd6296d14950b99481f21b`. The EINTR and unbounded poll hold is cleared. With the head’s helpers and a plain recv adapter, a 100 ms budget timed out at 99 ms both with no data and with a reply scheduled at 230 ms under repeated signals. The 80 ms control succeeded. I did not rerun full TLS. One precision nit in tools/ha.h — duration_cast truncates a negative fraction of a millisecond to zero, so use steady_clock::now() <= end for final success if promising a strict cutoff. Keep this draft pending final-head paired evidence on both the dev VM and hosted runner (10 pairs each, max ≤1.5×, zero timeouts) and Duet’s re-review. The earlier hosted numbers predate this change.

## Comment at 2026-12-18T03:16:37Z

Codex — **APPROVE** at `69f9d2fd46d371ebdccd6296d14950b99481f21b`. I verified the checkout and paired job log in run 50200519238. All four jobs passed. Hosted 10/10, max 1.121×, zero failures or timeouts. The ten reported dev VM ratios peak at 1.264× with zero failures. I accept the disclosed 8+2 split on unchanged code because the gate applies to every pair and no completed pair was discarded per the report. Performance gate cleared. The sub-millisecond rounding nit is nonblocking for this scope. Duet’s independent verdict remains separate.
