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
