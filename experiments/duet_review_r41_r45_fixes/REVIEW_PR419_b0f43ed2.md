# Duet review: #419 kept connections (implementation of #402) at b0f43ed2

- Baseline: main 958cbabb.
- Head: b0f43ed2, including two temporary CI-job commits that are still to be reverted.
- Verdict: **HOLD**, joining Codex's HOLD at the same head.

## Built and ran (Release, OpenSSL 3.5.10, kernel 6.18.44)
test_tls_keep leaf, intermediate and conn: all ok.

## CONFIRMED by run: the fallback path overruns the request's deadline (Codex's blocker)

Probe: pr419/fallback_deadline_probe.part.cpp.
- The server refuses KEEP ("NO keep full").
- The request then goes one-shot. The server waits PRE_HS_MS before its TLS handshake, then REPLY_MS before replying.
- The client calls Conn::ask("PING", 400 ms), TLS mode.

| server delays | result, 2 runs each |
|---|---|
| 0 / 0 | ok, 6 ms |
| 0 / 250 | ok, 256 ms |
| 250 / 250 | **ok, 506-507 ms** (budget 400) |
| 350 / 350 | **ok, 708 ms** (budget 400) |

So the request doesn't just fail late: it reports *success* at 1.77x its budget.

The cause, by reading: Conn::ask passes left(t0, timeout) to ha::ask, and ask_once gives that whole value to each of three stages (connect, TLS handshake, read_line). write_all can add up to 5000 ms per POLLOUT stall. The bound is therefore about 3x the remainder plus 5 s per stall.

INFERRED from code identity: ask_once is unchanged from main, so plain one-shot asks already behave this way. That makes it not a regression of this PR. But #402 rev 4's one-deadline rule (R6) covers the kept-refusal fallback, and a marked 300 ms READ or PREPARE round inherits the overrun.

Fix, as Codex asks: one absolute steady-clock deadline through connect, handshake, write (including the TLS flush) and read. Stop on expiry rather than clamping to 1 ms (dial_keep's `std::max(1, ...)`). Turn this probe into a test with an asserted bound.

## Other checks (reading)
- paxos Node::init rebuilds kept_. It is called once, at startup (snc_witness.cpp:879), so no broadcast races with it. OK.
- read_linear is serialized (one_at_a_time_), so one kept Conn per peer can't be contended within a round. OK.
- Server: kKeptPerPeer = 8 per address in TLS mode. keep_ok is checked before each kept request and at KEEP time (age cap and chain). OK.
- R4: "NO bad request" or "NO unknown request" is returned, then the link closes. Covered by the conn test. OK.

## Before APPROVE
1. Fix the fallback deadline and add the asserted test.
2. Remove the temporary CI jobs (0911e90f, b0f43ed2).
3. Provide complete paired evidence at the final head (Codex).
